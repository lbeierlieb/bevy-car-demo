//! Junctions: which road goes through and which come to it, and how a road lies where it
//! comes to another (`Lie`: its cross slope, how much of its crown is left and how much its
//! surface counts where it overlaps the other's).
//!
//! - **The through road** (`through`): at a node where three or more arms of roads leave,
//!   two of them are one road going through: the pair whose worse class is best (a
//!   roundabout's ring before any, ramps after the numbered roads), of those one going near
//!   straight on (`STRAIGHT`), then whose better class is best, then the wider, then the
//!   straighter. A pair bending more than
//!   `SHARP` is only taken where there's no other. Every other arm comes to them: it
//!   **yields**. Railways are no arms (a crossing's road and rails share their height).
//! - **A road that yields** never moves the one it comes to: its own height at the node and
//!   its ties to the through road's surface act on it alone (`Problem::ties`' one-way
//!   ones). Within the through road's edges its surface is the through road's (height and
//!   slope both ways, no crown, and next to no weight in the game's blend); from the edge on
//!   it goes on along the through road's crossfall and bends into its own profile, its cross
//!   slope turning from the through road's gradient to its own crown over `EASE`
//!   (`Follow`).
//! - **A through road that bends at the node** (two roads meeting at an angle, with others
//!   there or not) lies there in the one plane that both arms' gradients span, its crown
//!   coming back over `EASE` (`lie_in_planes`).
//! - **A road mapped round a corner** (`cut`), another going on straight from one of its two
//!   halves: it's cut there, so the half that turns off comes to the other two.
//! - Roads that overlap without a node of both pull each other as they always did, unless
//!   one yields to the other: a path to a road for cars, and any road to one of a better
//!   class.
//! - **A two-way road splitting into one-way ones** (`split`), one leaving it and one coming
//!   in at the same node, both within `STRAIGHT_ON` of straight on, and nothing else there:
//!   each one-way road starts on the two-way road's lane its way instead of its middle,
//!   half as wide as it there, going on as that lane does, and comes over to its own line
//!   (and width, and crown) over a stretch the shorter the more it turns off. The node stays
//!   the end of all three (`Road::joints` has its place for the game).
//! - **Any other one-way road** leaving or joining a two-way one at a node others meet at
//!   too, within `STRAIGHT_ON` of straight on (`beside`): a side road like any other, but it
//!   starts on the two-way road's lane its way as well (unless it's about as wide as that
//!   road, `AS_WIDE`: the street itself going on), shifted over from its own line over `BESIDE`: a slip road leaves the right lane, and two at one node don't cross.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::Point;
use crate::geometry::{add, distance, dot, length, perp, scale, sub, unit};
use crate::roads::{Road, RoadKind};

/// How a road's surface lies at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lie {
    /// Rising this much per metre to the right (as seen along its points), added to the crown.
    pub bank: f64,
    /// How much of its crown it has (0 to 1).
    pub crown: f64,
    /// How much it counts where it overlaps other roads (0 to 1; the game's blend).
    pub share: f64,
}

impl Default for Lie {
    fn default() -> Self {
        Self {
            bank: 0.0,
            crown: 1.0,
            share: 1.0,
        }
    }
}

/// Two arms whose directions' cosine is below this go straight through.
const STRAIGHT: f64 = -0.85;
/// ... and above this bend too sharply to be a through road if there's another pair: numbered
/// roads (up to `NUMBERED`), and lesser ones.
const SHARP: [f64; 2] = [0.2, -0.3];
const NUMBERED: i32 = 8;
/// A road coming to another takes its own cross slope from the other's edge on over this
/// far (m)...
const EASE: f64 = 8.0;
/// ...and its full weight in the game's blend over this far.
const SHARE: f64 = 3.0;
/// The least a road counts (never quite nothing: it may be the only one at a point).
pub const LEAST: f64 = 1.0 / 255.0;
/// Between bending by these cosines a through road comes to lie wholly in a plane.
const BENDS: [f64; 2] = [-0.97, -0.8];
/// The steepest that plane is taken as.
const STEEPEST: f64 = 0.25;

/// One-way roads splitting off a two-way one go on within this angle's cosine of it (60°).
const STRAIGHT_ON: f64 = 0.5;
/// A two-way road narrower than this has no lane each way (m; the game's `MIN_WIDTH`).
const TWO_LANES: f64 = 4.0;
/// A one-way road comes over to its own line over this far for each radian it turns off (m
/// times radians), so it strays about 2 m from it at most...
const OVER: f64 = 6.0;
/// ...but over this far at least and at most (m), and never over more of it than this.
const OVER_LEAST: f64 = 12.0;
const OVER_MOST: f64 = 40.0;
const OVER_SHARE: f64 = 0.45;
/// How far from the node a one-way road's direction is taken (m).
const AIM: f64 = 10.0;
/// Another one-way road at a two-way one is shifted over over this far (m), at most this
/// share of it.
const BESIDE: f64 = 15.0;
const BESIDE_SHARE: f64 = 0.4;
const AS_WIDE: f64 = 0.75;

pub fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn for_cars(road: &Road) -> bool {
    road.drivable() && !road.path && !road.raised
}

/// A road's class for who goes through (twice the map's, for what lies between two): a
/// roundabout's ring before any, a motorway's ramps after the numbered roads they come to,
/// paths last.
fn class(road: &Road) -> i32 {
    match road.path {
        true => 40,
        false if road.facts.roundabout => -1,
        false if road.facts.class == 0 && !road.shoulder => 9,
        false => 2 * i32::from(road.facts.class),
    }
}

/// The points of road `r` from its end `e`: their indices, and how far each is from there.
fn from_end(road: &Road, e: usize) -> Vec<(usize, f64)> {
    let n = road.points.len();
    let mut gone = 0.0;
    let mut last = None;
    let order: Box<dyn Iterator<Item = usize>> = match e {
        0 => Box::new(0..n),
        _ => Box::new((0..n).rev()),
    };
    order
        .map(|i| {
            if let Some(last) = last {
                gone += distance(road.points[last], road.points[i]);
            }
            last = Some(i);
            (i, gone)
        })
        .collect()
}

/// A two-way road splitting into one-way ones at a node: the road and its end, and the two.
pub struct Split {
    pub two_way: (usize, usize),
    pub ways: [(usize, usize); 2],
}

/// Lays the one-way roads a two-way road splits into onto its lanes (see the module's docs),
/// after `motorway::widen`. What lies beside the two-way road's middle is told by `lies` (the
/// two-way road's crossfall) and `down` (how far below its middle: `profiles` takes it off).
pub fn split(roads: &mut [Road]) -> Vec<Split> {
    // Per node: the ends of roads for cars there, and whether a road passes through it.
    let mut at: BTreeMap<i64, (Vec<(usize, usize)>, bool)> = BTreeMap::new();
    let mut uses: HashMap<i64, usize> = HashMap::new();
    for (r, road) in roads.iter().enumerate().filter(|(_, r)| r.drivable()) {
        let last = road.points.len() - 1;
        for (i, node) in road.nodes.iter().enumerate() {
            let Some(node) = node else { continue };
            *uses.entry(*node).or_default() += 1;
            if !for_cars(road) {
                continue;
            }
            let entry = at.entry(*node).or_default();
            match i {
                0 => entry.0.push((r, 0)),
                i if i == last => entry.0.push((r, 1)),
                _ => entry.1 = true,
            }
        }
    }
    let mut found = Vec::new();
    for (ends, through) in at.into_values() {
        if through || ends.len() != 3 {
            continue;
        }
        let two_way: Vec<_> = (ends.iter().copied())
            .filter(|&(r, _)| roads[r].facts.oneway == 0 && roads[r].width >= TWO_LANES)
            .collect();
        // Leaving the node, or coming to it, as driven.
        let of = |leaving: bool| {
            (ends.iter().copied())
                .filter(|&(r, e)| match roads[r].facts.oneway {
                    0 => false,
                    way => ((e == 0) == (way == 1)) == leaving,
                })
                .collect::<Vec<_>>()
        };
        let (out, into) = (of(true), of(false));
        let ([two], [out], [into]) = (&two_way[..], &out[..], &into[..]) else {
            continue;
        };
        if out.0 == into.0 || roads[out.0].shoulder || roads[into.0].shoulder {
            continue;
        }
        let aim = |(r, e): (usize, usize)| {
            let line = from_end(&roads[r], e);
            let far = line.iter().find(|p| p.1 >= AIM).or(line.last()).unwrap();
            unit(sub(roads[r].points[far.0], roads[r].points[line[0].0]))
        };
        // On past the two-way road's end, as its last metres go.
        let on = scale(aim(*two), -1.0);
        if [*out, *into]
            .iter()
            .any(|&end| dot(aim(end), on) < STRAIGHT_ON)
        {
            continue;
        }
        found.push(Split {
            two_way: *two,
            ways: [*out, *into],
        });
    }
    for split in &found {
        let (t, te) = split.two_way;
        let line = from_end(&roads[t], te);
        let node = roads[t].points[line[0].0];
        let near = line.get(1).map_or(node, |p| roads[t].points[p.0]);
        let on = unit(sub(node, near));
        let (width, crown) = (roads[t].widths[line[0].0], roads[t].crown());
        let aside = width / 4.0;
        for (k, &(r, e)) in split.ways.iter().enumerate() {
            // The one leaving is on the right, the other on the left.
            let side = if k == 0 { 1.0 } else { -1.0 };
            let line = from_end(&roads[r], e);
            let total = line.last().unwrap().1;
            let own = unit(sub(
                roads[r].points[line.iter().find(|p| p.1 >= AIM).or(line.last()).unwrap().0],
                node,
            ));
            let turn = dot(own, on).clamp(-1.0, 1.0).acos();
            // (No further than another road meets it.)
            let shared = (line[1..].iter())
                .find(|p| roads[r].nodes[p.0].is_some_and(|n| uses[&n] > 1))
                .map_or(f64::INFINITY, |p| p.1);
            let over = (OVER / turn.max(1e-3))
                .clamp(OVER_LEAST, OVER_MOST)
                .min(OVER_SHARE * total)
                .min(shared)
                .max(1e-3);
            let start = add(node, scale(perp(on), side * aside));
            let road = &mut roads[r];
            let n = road.points.len();
            road.lies.resize(n, Lie::default());
            road.down.resize(n, 0.0);
            // Its surface falls outwards as the two-way road's does: to the right of `on` for
            // the one leaving, to the left for the other; its points may run either way.
            let along = if e == 0 { 1.0 } else { -1.0 };
            for &(i, s) in line.iter().filter(|p| p.1 < over) {
                let w = smooth(s / over);
                let lane = add(start, scale(on, s));
                let p = road.points[i];
                road.points[i] = add(scale(lane, 1.0 - w), scale(p, w));
                road.lies[i].bank = -crown * side * along * (1.0 - w);
                road.lies[i].crown = w;
                road.down[i] = crown * aside * (1.0 - w);
            }
            road.joints[e] = Some(node);
            road.ends[e] = (width / 2.0, over);
            let total = length(&road.points);
            let mut gone = 0.0;
            for i in 0..n {
                if i > 0 {
                    gone += distance(road.points[i - 1], road.points[i]);
                }
                road.widths[i] = road.width_at(gone, total);
            }
        }
    }
    beside(roads);
    found
}

/// How far from its middle the lane is that a two-way road's traffic keeps to (the rightmost
/// its way).
fn lane_middle(road: &Road, i: usize) -> f64 {
    let (a, b) = (road.facts.forward.count, road.facts.backward.count);
    let lanes = match (a, b) {
        (0, _) | (_, 0) => 2.0,
        _ => f64::from(a) + f64::from(b),
    };
    road.widths[i] / 2.0 * (1.0 - 1.0 / lanes)
}

/// Shifts the other one-way roads at two-way ones' nodes onto their lane there (see the
/// module's docs).
fn beside(roads: &mut [Road]) {
    // Per node, the arms of the two-way roads for cars there, and how many arms of any.
    let mut at: HashMap<i64, (Vec<(usize, usize, Point)>, usize)> = HashMap::new();
    for (r, road) in roads.iter().enumerate().filter(|(_, r)| for_cars(r)) {
        let n = road.points.len();
        for (i, node) in road.nodes.iter().enumerate() {
            let Some(node) = node else { continue };
            for step in [-1isize, 1] {
                let Some(j) = i.checked_add_signed(step).filter(|&j| j < n) else {
                    continue;
                };
                let entry = at.entry(*node).or_default();
                entry.1 += 1;
                if road.facts.oneway == 0 && road.widths[i] >= TWO_LANES {
                    let out = unit(sub(road.points[j], road.points[i]));
                    entry.0.push((r, i, out));
                }
            }
        }
    }
    let mut moves = Vec::new();
    for (r, road) in roads.iter().enumerate() {
        if !for_cars(road) || road.facts.oneway == 0 || road.shoulder {
            continue;
        }
        for e in 0..2 {
            let line = from_end(road, e);
            let node = road.nodes[line[0].0];
            let Some((arms, count)) = node.and_then(|n| at.get(&n)) else {
                continue;
            };
            if *count < 3 || road.joints[e].is_some() || line.len() < 2 {
                continue;
            }
            let here = road.points[line[0].0];
            let own = unit(sub(road.points[line[1].0], here));
            let Some(&(two, i, out)) = (arms.iter())
                .filter(|a| a.0 != r && -dot(a.2, own) > STRAIGHT_ON)
                .min_by(|a, b| dot(a.2, own).total_cmp(&dot(b.2, own)))
            else {
                continue;
            };
            let on = scale(out, -1.0);
            // Leaving the node its lane is on the right going on, else on the left.
            let leaving = (e == 0) == (road.facts.oneway == 1);
            let side = if leaving { 1.0 } else { -1.0 };
            // One about as wide goes on as the road itself, not as a lane of it.
            if road.widths[line[0].0] > AS_WIDE * roads[two].widths[i] {
                continue;
            }
            let aside = lane_middle(&roads[two], i) * side;
            moves.push((r, e, here, scale(perp(on), aside)));
        }
    }
    for (r, e, node, over) in moves {
        let line = from_end(&roads[r], e);
        let reach = BESIDE.min(BESIDE_SHARE * line.last().unwrap().1).max(1e-3);
        let road = &mut roads[r];
        for (i, s) in line {
            let w = 1.0 - smooth(s / reach);
            road.points[i] = add(road.points[i], scale(over, w));
        }
        road.joints[e] = Some(node);
    }
}

/// A road leaving a node: the road, its point at the node and the next one along the arm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    pub road: usize,
    pub at: usize,
    pub next: usize,
    pub direction: Point,
}

/// Who goes through where roads meet.
#[derive(Default)]
pub struct Through {
    /// Per node the two arms going through (also where only two roads' ends meet).
    pub pairs: BTreeMap<i64, [Arm; 2]>,
    /// The points of roads (road, point) that come to a through road at their node.
    pub yields: HashSet<(usize, usize)>,
    /// (road, the through road it comes to), of the arms' roads.
    pub to: Vec<(usize, usize)>,
}

/// The through roads (see the module's docs); the one-way roads of `splits` share their
/// node's height with the two-way road's end as equals.
pub fn through(roads: &[Road], splits: &[Split]) -> Through {
    let mut arms: BTreeMap<i64, Vec<Arm>> = BTreeMap::new();
    for (r, road) in roads.iter().enumerate() {
        if !road.drivable() || road.kind == RoadKind::Ballast {
            continue;
        }
        let p = &road.points;
        for (i, node) in road.nodes.iter().enumerate() {
            let Some(node) = *node else { continue };
            for step in [-1isize, 1] {
                // A few metres on, but not past another node.
                let (mut j, mut gone) = (i, 0.0);
                while let Some(k) = j.checked_add_signed(step).filter(|&k| k < p.len()) {
                    gone += distance(p[j], p[k]);
                    j = k;
                    if gone >= 4.0 {
                        break;
                    }
                }
                if gone < 0.05 {
                    continue;
                }
                arms.entry(node).or_default().push(Arm {
                    road: r,
                    at: i,
                    next: i.checked_add_signed(step).unwrap(),
                    direction: unit(sub(p[j], p[i])),
                });
            }
        }
    }
    let split_nodes: HashSet<i64> = (splits.iter())
        .filter_map(|s| {
            let nodes = &roads[s.two_way.0].nodes;
            nodes[if s.two_way.1 == 0 { 0 } else { nodes.len() - 1 }]
        })
        .collect();
    let mut out = Through::default();
    for (node, here) in arms {
        if here.len() < 2 || split_nodes.contains(&node) {
            continue;
        }
        type Rank = (bool, i32, bool, i32, i64, i64);
        let mut best: Option<(Rank, usize, usize)> = None;
        for a in 0..here.len() {
            for b in a + 1..here.len() {
                let (ra, rb) = (&roads[here[a].road], &roads[here[b].road]);
                let bend = dot(here[a].direction, here[b].direction);
                let (ca, cb) = (class(ra), class(rb));
                let widths = ra.widths[here[a].at] + rb.widths[here[b].at];
                let straight = bend < STRAIGHT;
                let rank = (
                    bend > SHARP[usize::from(ca.max(cb) > NUMBERED)],
                    ca.max(cb),
                    !straight,
                    ca.min(cb),
                    if straight {
                        -(widths * 100.0).round() as i64
                    } else {
                        0
                    },
                    (bend * 1e4).round() as i64,
                );
                if best.is_none_or(|(b, _, _)| rank < b) {
                    best = Some((rank, a, b));
                }
            }
        }
        let Some((_, a, b)) = best else { continue };
        let pair = [here[a], here[b]];
        for arm in &here {
            if pair.iter().any(|p| p.road == arm.road) {
                continue;
            }
            out.yields.insert((arm.road, arm.at));
            out.to.extend(pair.iter().map(|p| (arm.road, p.road)));
        }
        out.pairs.insert(node, pair);
    }
    out
}

/// Cuts the roads for cars that go on through a node where only one of their two arms there
/// goes through (see the module's docs), the pieces in the road's place. Returns per road
/// then the one it was before.
pub fn cut(roads: &mut Vec<Road>) -> Vec<usize> {
    let through = through(roads, &[]);
    let mut cuts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for pair in through.pairs.values() {
        for (arm, other) in [(pair[0], pair[1]), (pair[1], pair[0])] {
            let road = &roads[arm.road];
            let inside = arm.at > 0 && arm.at + 1 < road.points.len();
            if inside && arm.road != other.road && for_cars(road) && !road.bridge && !road.shoulder
            {
                cuts.entry(arm.road).or_default().push(arm.at);
            }
        }
    }
    let mut from = Vec::new();
    for (r, whole) in std::mem::take(roads).into_iter().enumerate() {
        let n = whole.points.len();
        let mut at = cuts.remove(&r).unwrap_or_default();
        at.sort_unstable();
        at.dedup();
        let bounds: Vec<usize> = [0].into_iter().chain(at).chain([n - 1]).collect();
        for w in bounds.windows(2) {
            let mut piece = Road {
                widths: whole.widths[w[0]..=w[1]].to_vec(),
                points: whole.points[w[0]..=w[1]].to_vec(),
                nodes: whole.nodes[w[0]..=w[1]].to_vec(),
                ..whole.clone()
            };
            // Its lanes' turns are for its own ends.
            if w[1] + 1 < n {
                piece.facts.forward.turns = Default::default();
            }
            if w[0] > 0 {
                piece.facts.backward.turns = Default::default();
            }
            roads.push(piece);
            from.push(r);
        }
    }
    from
}

/// Which roads yield to which, through all the pieces a road is mapped in.
pub struct Order {
    /// Per road the one its pieces are told by.
    chain: Vec<usize>,
    /// (road, chain) it yields to.
    to: HashSet<(usize, usize)>,
}

impl Order {
    /// `chain`: per road, the road its through pieces are told by.
    pub fn new(through: &Through, chain: Vec<usize>) -> Self {
        let to = (through.to.iter())
            .filter(|&&(a, b)| chain[a] != chain[b])
            .map(|&(a, b)| (a, chain[b]))
            .collect();
        Self { chain, to }
    }

    /// Whether road `a` yields to road `b`: at a node, or by what they are where they
    /// overlap. (Two that each yield to the other at some node are equals elsewhere.)
    pub fn yields(&self, roads: &[Road], a: usize, b: usize) -> bool {
        if self.chain[a] == self.chain[b] {
            return false;
        }
        match (self.at_node(a, b), self.at_node(b, a)) {
            (true, true) | (false, true) => return false,
            (true, false) => return true,
            (false, false) => {}
        }
        let rails = |r: usize| roads[r].kind == RoadKind::Ballast;
        !rails(a) && !rails(b) && class(&roads[a]) > class(&roads[b])
    }

    /// Whether two roads are pieces of one going through.
    pub fn same(&self, a: usize, b: usize) -> bool {
        self.chain[a] == self.chain[b]
    }

    /// Whether road `a` yields to road `b` (or a piece of it) at a node.
    pub fn at_node(&self, a: usize, b: usize) -> bool {
        self.to.contains(&(a, self.chain[b]))
    }
}

/// A point of a road by the through road it comes to: the through road's segment nearest,
/// how far along it (0 to 1), how far off its middle (right as seen along it) and how far
/// beyond its edge (negative: inside).
#[derive(Clone, Copy, Debug)]
pub struct Follow {
    pub road: usize,
    pub segment: usize,
    pub t: f64,
    pub side: f64,
    pub beyond: f64,
}

impl Follow {
    /// How much of the through road's slope the point has.
    pub fn ease(&self) -> f64 {
        1.0 - smooth(self.beyond.max(0.0) / EASE)
    }
}

/// Per road that yields to one at a node: per point what it follows, from that node out to `EASE` beyond its edge.
pub fn follows(
    roads: &[Road],
    through: &Through,
    order: &Order,
) -> HashMap<usize, Vec<Option<Follow>>> {
    const CELL: f64 = 16.0;
    let cell = |(x, z): Point| ((x / CELL).floor() as i32, (z / CELL).floor() as i32);
    let on_ground = |r: &Road| r.drivable() && !r.bridge;
    let wanted: HashSet<usize> = order.to.iter().map(|&(_, chain)| chain).collect();
    let mut cells: HashMap<(i32, i32), Vec<(usize, usize)>> = HashMap::new();
    for (r, road) in roads.iter().enumerate() {
        if !on_ground(road) || !wanted.contains(&order.chain[r]) {
            continue;
        }
        for (i, w) in road.points.windows(2).enumerate() {
            let reach = road.widths[i].max(road.widths[i + 1]) / 2.0 + EASE;
            let lo = cell((w[0].0.min(w[1].0) - reach, w[0].1.min(w[1].1) - reach));
            let hi = cell((w[0].0.max(w[1].0) + reach, w[0].1.max(w[1].1) + reach));
            for cx in lo.0..=hi.0 {
                for cz in lo.1..=hi.1 {
                    cells.entry((cx, cz)).or_default().push((r, i));
                }
            }
        }
    }
    let mut yielding: Vec<usize> = order.to.iter().map(|&(a, _)| a).collect();
    yielding.sort_unstable();
    yielding.dedup();
    let mut out = HashMap::new();
    for a in yielding.into_iter().filter(|&a| on_ground(&roads[a])) {
        let nearest: Vec<Option<Follow>> = (roads[a].points.iter())
            .map(|&p| {
                let mut best: Option<Follow> = None;
                for &(b, j) in cells.get(&cell(p)).into_iter().flatten() {
                    if b == a || !order.at_node(a, b) {
                        continue;
                    }
                    let other = &roads[b];
                    let (q0, q1) = (other.points[j], other.points[j + 1]);
                    let d = sub(q1, q0);
                    let t = (dot(sub(p, q0), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0);
                    let off = sub(p, add(q0, scale(d, t)));
                    let distance = off.0.hypot(off.1);
                    let half = (other.widths[j] * (1.0 - t) + other.widths[j + 1] * t) / 2.0;
                    let beyond = distance - half;
                    if beyond < EASE && best.is_none_or(|b| beyond < b.beyond) {
                        let right = dot(off, perp(d)) >= 0.0;
                        best = Some(Follow {
                            road: b,
                            segment: j,
                            t,
                            side: if right { distance } else { -distance },
                            beyond,
                        });
                    }
                }
                best
            })
            .collect();
        // Only where it comes away from the through road's inside, not where it passes near.
        let mut kept: Vec<Option<Follow>> = vec![None; nearest.len()];
        // (Inside from a node where it yields on: elsewhere the two may meet the other way
        // round, or only touch.)
        let within = |i: usize| nearest[i].is_some_and(|f| f.beyond <= 0.0);
        let mut inside = std::collections::BTreeSet::new();
        for i in (0..nearest.len()).filter(|&i| through.yields.contains(&(a, i)) && within(i)) {
            inside.insert(i);
            for step in [-1isize, 1] {
                let mut j = i;
                while let Some(k) = (j.checked_add_signed(step))
                    .filter(|&k| k < nearest.len() && within(k) && inside.insert(k))
                {
                    j = k;
                }
            }
        }
        for &i in &inside {
            kept[i] = nearest[i];
            for step in [-1isize, 1] {
                let (mut j, mut most) = (i, 0.0f64);
                while let Some(k) = j.checked_add_signed(step).filter(|&k| k < nearest.len()) {
                    let Some(f) = nearest[k].filter(|f| f.beyond > 0.0 && f.beyond >= most - 0.1)
                    else {
                        break;
                    };
                    if kept[k].is_none_or(|old| f.beyond < old.beyond) {
                        kept[k] = Some(f);
                    }
                    most = most.max(f.beyond);
                    j = k;
                }
            }
        }
        if !inside.is_empty() {
            out.insert(a, kept);
        }
    }
    out
}

/// Sets how the roads lie once their heights are found (see the module's docs): every road's
/// ends count less in the blend; through roads bending at a node lie in a plane there; and
/// roads coming to a through road take its surface.
pub fn lie(roads: &mut [Road], through: &Through, follows: &HashMap<usize, Vec<Option<Follow>>>) {
    for road in roads.iter_mut().filter(|r| r.drivable()) {
        road.lies.resize(road.points.len(), Lie::default());
        for e in 0..2 {
            for (i, s) in from_end(road, e) {
                if s >= SHARE {
                    break;
                }
                road.lies[i].share = road.lies[i].share.min((s / SHARE).max(0.02));
            }
        }
    }
    lie_in_planes(roads, through);
    let mut order: Vec<usize> = follows.keys().copied().collect();
    order.sort_by_key(|&r| (class(&roads[r]), r));
    let own: HashMap<usize, Vec<Lie>> = (order.iter())
        .map(|&r| (r, roads[r].lies.clone()))
        .collect();
    // (Twice: one it comes to may itself come to another, in either order.)
    for _ in 0..2 {
        for &r in &order {
            for (i, follow) in follows[&r].iter().enumerate() {
                let Some(f) = follow else { continue };
                let (rise, height) = roads[f.road].slope_at(f.segment, f.t, f.side);
                let n = roads[r].points.len();
                let ahead = unit(sub(
                    roads[r].points[(i + 1).min(n - 1)],
                    roads[r].points[i.saturating_sub(1)],
                ));
                let w = f.ease();
                let own = own[&r][i];
                let road = &mut roads[r];
                road.lies[i] = Lie {
                    bank: dot(rise, perp(ahead)) * w + own.bank * (1.0 - w),
                    crown: own.crown * (1.0 - w),
                    share: (f.beyond / SHARE).clamp(LEAST, 1.0),
                };
                if f.beyond <= 0.0 {
                    road.heights[i] = height;
                }
            }
        }
    }
}

/// The through roads bending at their node lie in a plane there.
fn lie_in_planes(roads: &mut [Road], through: &Through) {
    for pair in through.pairs.values() {
        let bend = dot(pair[0].direction, pair[1].direction);
        let most = smooth((bend - BENDS[0]) / (BENDS[1] - BENDS[0]));
        let square =
            pair[0].direction.0 * pair[1].direction.1 - pair[0].direction.1 * pair[1].direction.0;
        if most <= 0.0 || square.abs() < 0.1 || pair.iter().any(|a| roads[a.road].bridge) {
            continue;
        }
        // Each arm's rise over its first metres, along its direction there.
        let rises = pair.map(|arm| {
            let road = &roads[arm.road];
            let step = arm.next as isize - arm.at as isize;
            let (mut i, mut gone) = (arm.at, 0.0);
            while let Some(j) = (i.checked_add_signed(step)).filter(|&j| j < road.points.len()) {
                gone += distance(road.points[i], road.points[j]);
                i = j;
                if gone >= 4.0 {
                    break;
                }
            }
            let line = sub(road.points[i], road.points[arm.at]);
            (line, road.heights[i] - road.heights[arm.at])
        });
        // The plane through both.
        let [(a, ha), (b, hb)] = rises;
        let det = a.0 * b.1 - a.1 * b.0;
        if det.abs() < 1e-3 {
            continue;
        }
        let mut plane = ((ha * b.1 - hb * a.1) / det, (a.0 * hb - b.0 * ha) / det);
        let steep = plane.0.hypot(plane.1);
        if steep > STEEPEST {
            plane = scale(plane, STEEPEST / steep);
        }
        for arm in pair {
            let road = &mut roads[arm.road];
            let half = road.widths[arm.at] / 2.0;
            let step = arm.next as isize - arm.at as isize;
            let (mut i, mut gone) = (arm.at, 0.0);
            loop {
                let w = most * (1.0 - smooth((gone - half) / EASE));
                if w <= 0.0 {
                    break;
                }
                let n = road.points.len();
                let ahead = unit(sub(
                    road.points[(i + 1).min(n - 1)],
                    road.points[i.saturating_sub(1)],
                ));
                let lie = &mut road.lies[i];
                lie.bank = dot(plane, perp(ahead)) * w + lie.bank * (1.0 - w);
                lie.crown *= 1.0 - w;
                let Some(j) = i.checked_add_signed(step).filter(|&j| j < n) else {
                    break;
                };
                gone += distance(road.points[i], road.points[j]);
                i = j;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roads::profiles;

    fn road(width: f64, class: u8, mapped: &[(i64, Point)]) -> Road {
        let mut road = Road::new(RoadKind::Asphalt, width, false, mapped);
        road.facts.class = class;
        road
    }

    /// A through road along x, mapped in two pieces meeting at node 1, and a side road
    /// leaving it there towards +z.
    fn junction(side: u8) -> Vec<Road> {
        vec![
            road(6.0, 4, &[(0, (-80.0, 0.0)), (1, (0.0, 0.0))]),
            road(6.0, 4, &[(1, (0.0, 0.0)), (2, (80.0, 0.0))]),
            road(5.0, side, &[(1, (0.0, 0.0)), (3, (0.0, 60.0))]),
        ]
    }

    fn lay(roads: &mut [Road], lidar: impl Fn(Point) -> f64) -> Through {
        profiles(roads, &HashMap::new(), &HashSet::new(), &[], lidar)
    }

    #[test]
    fn the_better_class_goes_through_then_the_straighter_pair() {
        let pair = |roads: &[Road]| {
            let mut pair = through(roads, &[]).pairs[&1].map(|a| a.road);
            pair.sort();
            pair
        };
        // Equals: straight on.
        assert_eq!(pair(&junction(4)), [0, 1]);
        // A better road bends round the corner, the lesser one goes straight on.
        let mut bend = junction(3);
        bend[0].facts.class = 3;
        assert_eq!(pair(&bend), [0, 2]);
        // Before a ring, whatever the class.
        let mut ring = junction(0);
        (ring[0].facts.roundabout, ring[1].facts.roundabout) = (true, true);
        assert_eq!(pair(&ring), [0, 1]);
    }

    /// A road mapped round a corner with another going straight on from it is cut there.
    #[test]
    fn a_road_round_a_corner_is_cut() {
        let mut roads = vec![
            road(
                6.0,
                6,
                &[
                    (0, (-80.0, 0.0)),
                    (4, (-3.0, 0.0)),
                    (1, (0.0, 0.0)),
                    (5, (0.0, 3.0)),
                    (3, (0.0, 60.0)),
                ],
            ),
            road(6.0, 6, &[(1, (0.0, 0.0)), (2, (80.0, 0.0))]),
        ];
        assert_eq!(cut(&mut roads), [0, 0, 1]);
        assert_eq!(roads.len(), 3);
        assert_eq!(
            (roads[0].nodes[0], *roads[0].nodes.last().unwrap()),
            (Some(0), Some(1))
        );
        assert_eq!(
            (roads[1].nodes[0], *roads[1].nodes.last().unwrap()),
            (Some(1), Some(3))
        );
        let through = through(&roads, &[]);
        assert_eq!(through.yields, HashSet::from([(1, 0)]));
        // Going straight on itself it stays whole.
        let mut roads = vec![
            road(
                6.0,
                6,
                &[(0, (-80.0, 0.0)), (1, (0.0, 0.0)), (2, (80.0, 0.0))],
            ),
            road(6.0, 6, &[(1, (0.0, 0.0)), (3, (0.0, 60.0))]),
        ];
        assert_eq!(cut(&mut roads), [0, 1]);
    }

    /// A side road climbing away steeply leaves the through road as it is without it, and
    /// comes to its surface at its edge, sloping as it does there.
    #[test]
    fn a_side_road_comes_to_the_through_roads_surface() {
        // The through road climbs 1 in 25; the hill beside it 1 in 8.
        let lidar = |(x, z): Point| 100.0 + x / 25.0 + (z - 3.0).max(0.0) / 8.0;
        let mut alone = junction(6);
        alone.truncate(2);
        lay(&mut alone, lidar);
        let mut roads = junction(6);
        lay(&mut roads, lidar);
        for (a, b) in roads.iter().zip(&alone) {
            for (h, g) in a.heights.iter().zip(&b.heights) {
                assert!((h - g).abs() < 2e-3, "moved by {}", h - g);
            }
        }
        // Across the side road's mouth both surfaces, and a metre out of it hardly apart.
        let (main, side) = (&roads[1], &roads[2]);
        for (z, x, most) in [(3.0, 0.0, 5e-3), (3.0, 2.0, 5e-3), (4.0, 2.0, 0.06)] {
            let through = main.surface(x as usize, 0.0, z);
            // (Right along +z is −x.)
            let own = side.surface(z as usize, 0.0, -x);
            assert!(
                (through - own).abs() < most,
                "{} at {x}, {z}",
                through - own
            );
        }
        // Within its edge it leaves the surface to the through road.
        assert!(side.lie(1).share < 0.01 && side.lie(20).share == 1.0);
        assert!(side.lie(20).crown == 1.0 && side.lie(20).bank.abs() < 1e-9);
    }

    #[test]
    fn a_bent_through_road_lies_in_a_plane() {
        let lidar = |(x, z): Point| x / 20.0 + z / 12.0;
        let mut roads = vec![
            road(6.0, 4, &[(0, (-80.0, 0.0)), (1, (0.0, 0.0))]),
            road(6.0, 4, &[(1, (0.0, 0.0)), (2, (0.0, 80.0))]),
        ];
        lay(&mut roads, lidar);
        // Both roads' surfaces a metre outside the corner, along its diagonal.
        let last = roads[0].points.len() - 1;
        let first = roads[0].surface_at(last, -1.0);
        let second = roads[1].surface_at(0, -1.0);
        let (a, b) = (first - roads[0].heights[last], second - roads[1].heights[0]);
        // One plane: its fall over a metre north and over one east (the way each's left is).
        let grade = |r: &Road, i: usize, j: usize| r.heights[i] - r.heights[j];
        let (east, south) = (grade(&roads[0], last, last - 1), grade(&roads[1], 1, 0));
        assert!((a + south).abs() < 0.01, "{a} against {south}");
        assert!((b - east).abs() < 0.01, "{b} against {east}");
    }

    /// A 6.5 m road going east splits at the origin into a one-way road leaving it and one
    /// coming in, each turning off a little.
    #[test]
    fn a_two_way_road_splits_onto_its_lanes() {
        let mut roads = vec![
            road(6.5, 0, &[(0, (-60.0, 0.0)), (1, (0.0, 0.0))]),
            road(3.5, 0, &[(1, (0.0, 0.0)), (2, (90.0, 12.0))]),
            road(3.5, 0, &[(3, (90.0, -12.0)), (1, (0.0, 0.0))]),
        ];
        (roads[1].facts.oneway, roads[2].facts.oneway) = (1, 1);
        let splits = split(&mut roads);
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].two_way, (0, 1));
        profiles(
            &mut roads,
            &HashMap::new(),
            &HashSet::new(),
            &splits,
            |(x, _)| x / 30.0,
        );
        let (out, into) = (&roads[1], &roads[2]);
        let last = into.points.len() - 1;
        // Side by side, on the lanes to the right and to the left as seen going east.
        assert!(distance(out.points[0], (0.0, 1.625)) < 1e-9);
        assert!(distance(into.points[last], (0.0, -1.625)) < 1e-9);
        assert_eq!((out.widths[0], into.widths[last]), (3.25, 3.25));
        assert_eq!(out.joints, [Some((0.0, 0.0)), None]);
        // Along the lane at first, on their own line in the end, never overlapping.
        assert!(out.points[2].1 - out.points[0].1 < 0.1);
        let far = out.points[60];
        assert!((far.1 - far.0 * 12.0 / 90.0).abs() < 0.05, "{far:?}");
        for i in 0..40 {
            let gap = distance(out.points[i], into.points[last - i]);
            assert!(
                gap > (out.widths[i] + into.widths[last - i]) / 2.0 - 0.35,
                "{i}: {gap}"
            );
        }
        // Their surfaces and the two-way road's at the joint: middle, lane, edge.
        let end = roads[0].points.len() - 1;
        for side in [0.0, 1.0, 1.625, 3.0] {
            let both = roads[0].surface_at(end, side);
            let own = out.surface_at(0, side - 1.625);
            assert!((both - own).abs() < 2e-3, "{} at {side}", both - own);
            let own = into.surface_at(last, side - 1.625);
            assert!((both - own).abs() < 2e-3, "{} at -{side}", both - own);
        }
    }

    #[test]
    fn a_slip_road_leaves_a_road_going_on_from_its_lane() {
        let mut roads = junction(6);
        roads.pop();
        roads.push(road(3.5, 4, &[(1, (0.0, 0.0)), (3, (60.0, 25.0))]));
        roads[2].facts.oneway = 1;
        assert!(split(&mut roads).is_empty());
        assert!(distance(roads[2].points[0], (0.0, 1.5)) < 1e-9);
        assert_eq!(roads[2].joints[0], Some((0.0, 0.0)));
        // The road going on isn't touched.
        assert!(
            roads[..2]
                .iter()
                .all(|r| r.points.iter().all(|p| p.1 == 0.0))
        );
    }
}
