//! Slow driving by plan, forwards and backwards: how a car standing anywhere (on a lot, in a
//! garden, nose to a wall, in a dead end) gets onto a road facing the way it wants to go, or
//! turns round (`plan`), and the way over open ground from the roads to a place beside them
//! (`entries`). Searches over the ground round the car (`Ground`): what's drivable there and
//! what stands in the way. Made off the server's steps.
//!
//! The plan is the quickest found of a car's possible moves (arcs its lock turns, forwards or
//! back) to any point of a road, each road counted by how long it takes from there on: a search
//! over places and headings (a hybrid A*), led by how far each spot is from the roads.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::net::{Entry, Net, Pace, ToPlace, Turn, back};
use super::{Other, Turns};
use crate::car::Car;
use crate::physics::collision::Upright;
use crate::physics::surface::Surface;
use crate::road_graph::{Leg, OnRoad};

/// The ground is looked at in cells this wide (m), so many either way of the middle.
const CELL: f32 = 0.5;
const REACH: i32 = 90;
/// From one cell to the next the ground rises or falls by no more than this (m a metre): a
/// kerb and a steep bank are driven over slowly, a wall isn't.
const CLIMB: f32 = 0.35;
/// A cell is free for a car's middle this much farther from what stands there than half its
/// width (m); round where the car stands within `OWN` (m) even so.
const CLEAR: f32 = 0.15;
const OWN: f32 = 2.5;
/// How fast it's reckoned to go forwards and back (m/s), a change between them (s), and how much
/// longer off the road.
const FORWARD: f32 = 3.5;
const BACK: f32 = 2.2;
const CHANGE: f32 = 1.6;
const ROUGH: f32 = 1.3;
const GRASS: f32 = 3.0;
const FIELD: f32 = 6.0;
const WOODS: f32 = 10.0;
/// Across a slope steeper than what it climbs there, a car slides off its arcs: so much longer
/// again.
const SLIDES: f32 = 4.0;
/// A move is this long (m), looked at in so many places for what's in the way; its arcs are
/// this much wider than the lock turns.
const MOVE: f32 = 1.2;
const PLACES: usize = 2;
const WIDER: f32 = 1.2;
/// The bends of the moves, of the tightest.
const BENDS: [f32; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];
/// Places this near (m) at headings this alike (rad) count as one.
const SAME: f32 = 0.6;
const ALIKE: f32 = std::f32::consts::TAU / 40.0;
/// A move its wheels would only spin on (up a bank, or with one of them hanging), or that puts
/// its box on the ground, counts so much
/// longer (s): only where there's no other.
const STICKS: f32 = 60.0;
/// Down where it doesn't get up again so much (s): it may have to, a little beside its plan.
const NO_RETURN: f32 = 5.0;
/// With its axles twisted by this much against each other (m a metre of width) a wheel hangs.
const TWIST: f32 = 0.2;
/// The room it keeps at its sides and its ends (m).
const ROOM: Vec2 = Vec2::new(0.3, 0.2);
/// Along a line it keeps so much from what stands there at its ends and its sides (m), or it goes
/// there by moves.
const SPARE: Vec2 = Vec2::new(0.1, 0.2);
/// Its wheels are this far either side of its middle (m).
const WHEELS: f32 = 0.8;
/// Its box keeps so much of its height over the ground (its springs give).
const GROUNDED: f32 = 0.35;
/// So many places are looked at at most.
const MOST: usize = 80_000;
/// What's left counts so much more than what's driven: a plan sooner found, a little longer. Where
/// that finds none in time, again with more, and with what's left to turn: over open ground the
/// first search looks at every place there before it turns round.
const EAGER: [(f32, f32); 2] = [(1.5, 0.0), (2.5, 1.0)];
/// Aligned to a road: within this of its way (the cosine), its middle this far within the
/// road's edge or this near the road's middle (m).
const ALIGNED: f32 = 0.97;
const INSIDE: f32 = 0.15;
const MIDDLE: f32 = 0.5;
/// It's on a road where it could go straight on for so far too (m, places looked at).
const ON: [f32; 3] = [1.2, 2.4, 3.6];
/// ... and nobody of a queue stands within so far (m).
const JAMMED: f32 = 40.0;
/// Turning round is done here rather than where the way on from the road comes to it: there it
/// counts so much longer (s) within this far (m), and this near it's no way on.
const LATER: f32 = 40.0;
const NO_TURN: f32 = 150.0;
const TURN_NEAR: f32 = 30.0;
/// It's at a place this near it (m).
const THERE: f32 = 1.2;
/// Over open ground to a place it's reckoned to go this fast (m/s); so many roads near it are
/// tried.
const APRON: f32 = 5.0;
const ROADS: usize = 6;

/// Onto which leg of the roads, and how far along its stretch (m).
pub type Onto = (Leg, f32);

/// How a car stands: its rear axle's middle, the way it faces (unit) and the height it's at.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub rear: Vec2,
    pub forward: Vec2,
    pub height: f32,
}

/// What of a car counts for its moves (m): its box's middle ahead of the rear axle, half its
/// box's length and width, the arc its lock turns, and its middle (the body's) ahead of the
/// rear axle.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub ahead: f32,
    pub half: Vec2,
    pub radius: f32,
    pub middle: f32,
    /// Its axles this far apart, and its box's bottom this high over the ground.
    pub wheelbase: f32,
    pub belly: f32,
    pub pull: Pull,
}

/// How a car pulls away: with so much of its weight on dry asphalt, on ground as wet as this
/// (0 dry, 1 soaked).
#[derive(Clone, Copy, Debug)]
pub struct Pull {
    pub share: f32,
    pub wet: f32,
}

/// The least any car does.
const POOR_PULL: Pull = Pull {
    share: 0.45,
    wet: 0.0,
};

impl Pull {
    /// How steep a hill (m a metre) of `surface` it gets up from standing: what its driven
    /// wheels grip, less what the ground holds back.
    fn climbs(self, surface: Surface) -> f32 {
        // (One wheel spins first, and spinning they grip less.)
        const SPINNING: f32 = 0.55;
        const ROLLING: f32 = 0.012;
        SPINNING * self.share * surface.grip_in(self.wet, 1.0) - ROLLING * surface.rolling()
    }
}

/// How high the belly of a car built as `setup` is over the ground (m).
pub(super) fn belly(setup: &crate::car::CarSetup) -> f32 {
    setup.build.chassis().cg_height + setup.hull.center.y - setup.hull.half.y
}

impl Shape {
    /// Of a car built as `setup`, on ground as `wet` as it is.
    pub fn of(setup: &crate::car::CarSetup, wet: f32) -> Self {
        Self {
            ahead: setup.rear_z - setup.hull.center.z,
            half: Vec2::new(setup.hull.half.z, setup.hull.half.x),
            radius: 1.0 / Turns::of(setup).tightest,
            middle: setup.rear_z,
            wheelbase: setup.rear_z - setup.front_z,
            belly: belly(setup),
            pull: Pull {
                share: super::Grip::of(setup).accel / crate::physics::G,
                wet,
            },
        }
    }
}

impl Pose {
    pub fn of(car: &Car) -> Self {
        let forward = (car.body.rotation * Vec3::NEG_Z)
            .xz()
            .normalize_or(Vec2::NEG_Y);
        Self {
            rear: car.body.position.xz() - forward * car.setup.rear_z,
            forward,
            height: car.body.position.y,
        }
    }
}

/// A stretch driven one way: the rear axle's middle at each point, and the way the car faces.
#[derive(Clone, Debug)]
pub struct Run {
    pub back: bool,
    pub points: Vec<(Vec2, Vec2)>,
}

/// The moves, and the leg they come out on (how far along its stretch, m), or none: they end at
/// the place itself.
#[derive(Clone, Debug, Default)]
pub struct Moves {
    pub runs: Vec<Run>,
    pub onto: Option<Onto>,
    /// How long it all takes, to the place (s).
    pub time: f32,
}

#[derive(Clone, Copy)]
struct Spot {
    height: f32,
    /// Ground one gets to from the middle (whatever stands on it), and free for the car's middle.
    ground: bool,
    free: bool,
    seen: bool,
    /// How much longer a metre of it takes, and how steep it may be to be driven up (m a
    /// metre).
    rough: f32,
    climbs: f32,
}

/// The ground round a place.
struct Ground<'a> {
    net: &'a Net,
    origin: Vec2,
    spots: Vec<Spot>,
    /// What stands there, and which of it is near each spot.
    boxes: Vec<Upright>,
    near: Vec<Vec<u32>>,
    half_width: f32,
    pull: Pull,
}

const SIDE: usize = 2 * REACH as usize + 1;

impl<'a> Ground<'a> {
    /// Round `middle` at `height`, for a car `half_width` wide (m, half); `others` stand there
    /// too.
    fn new(
        net: &'a Net,
        (middle, height): (Vec2, f32),
        (half_width, pull): (f32, Pull),
        others: &[Other],
    ) -> Self {
        let origin = middle - Vec2::splat((REACH as f32 + 0.5) * CELL);
        let reach = (REACH as f32 + 4.0) * CELL;
        let mut boxes: Vec<Upright> = Vec::new();
        for obstacles in [&net.terrain.obstacles, &*net.barriers] {
            boxes.extend(obstacles.near(middle, reach));
        }
        boxes.extend(others.iter().map(|other| Upright {
            center: other.at,
            half: Vec2::new(other.half_length, other.half_width),
            bottom: height - 1.0,
            top: height + 1.5,
            angle: crate::maths::atan2(other.forward.y, other.forward.x),
        }));
        let unseen = Spot {
            height,
            ground: false,
            free: false,
            seen: false,
            rough: 1.0,
            climbs: 1.0,
        };
        let mut ground = Self {
            net,
            origin,
            spots: vec![unseen; SIDE * SIDE],
            near: vec![Vec::new(); SIDE * SIDE],
            boxes,
            half_width,
            pull,
        };
        for (k, b) in ground.boxes.iter().enumerate() {
            // (A car's box round its rear axle reaches no farther.)
            let out = b.half.length() + 5.0;
            let (lo, hi) = (b.center - out - origin, b.center + out - origin);
            let clip = |v: f32| (v / CELL).floor().clamp(0.0, SIDE as f32 - 1.0) as usize;
            if hi.cmplt(Vec2::ZERO).any() || lo.cmpgt(Vec2::splat(SIDE as f32 * CELL)).any() {
                continue;
            }
            for z in clip(lo.y)..=clip(hi.y) {
                for x in clip(lo.x)..=clip(hi.x) {
                    let p = origin + (Vec2::new(x as f32, z as f32) + 0.5) * CELL;
                    if away(b, p) < 5.0 {
                        ground.near[z * SIDE + x].push(k as u32);
                    }
                }
            }
        }
        ground.spread(middle);
        ground.slopes();
        ground
    }

    fn index(&self, p: Vec2) -> Option<usize> {
        let at = ((p - self.origin) / CELL).floor();
        let inside = at.cmpge(Vec2::ZERO).all() && at.cmplt(Vec2::splat(SIDE as f32)).all();
        inside.then(|| at.y as usize * SIDE + at.x as usize)
    }

    fn at(&self, index: usize) -> Vec2 {
        let at = Vec2::new((index % SIDE) as f32, (index / SIDE) as f32);
        self.origin + (at + 0.5) * CELL
    }

    /// The spots round `index`, and how far they are (m).
    fn around(index: usize) -> impl Iterator<Item = (usize, f32)> {
        let (x, z) = ((index % SIDE) as i32, (index / SIDE) as i32);
        (-1..=1)
            .flat_map(move |dz| (-1..=1).map(move |dx| (dx, dz)))
            .filter(move |&(dx, dz)| {
                let on = |v: i32| (0..SIDE as i32).contains(&v);
                (dx, dz) != (0, 0) && on(x + dx) && on(z + dz)
            })
            .map(move |(dx, dz)| {
                let index = (z + dz) as usize * SIDE + (x + dx) as usize;
                (index, Vec2::new(dx as f32, dz as f32).length() * CELL)
            })
    }

    /// Whether `b` counts at `height`: neither over a car there nor under its floor.
    fn counts(b: &Upright, height: f32) -> bool {
        b.bottom < height + 1.5 && b.top > height + 0.25
    }

    /// Finds the drivable ground from `middle` outwards.
    fn spread(&mut self, middle: Vec2) {
        let Some(first) = self.index(middle) else {
            return;
        };
        let terrain = &self.net.terrain;
        let start = terrain.ground(middle.x, middle.y, self.spots[first].height + 0.5);
        self.spots[first] = Spot {
            height: start.height,
            ground: true,
            free: true,
            seen: true,
            rough: 1.0,
            climbs: 1.0,
        };
        // (Evenly outwards: a bridge's deck is seen from the deck, before the way round its end
        // to below it is.)
        let mut next = VecDeque::from([first]);
        while let Some(index) = next.pop_front() {
            let from = self.spots[index].height;
            for (k, far) in Self::around(index) {
                if self.spots[k].seen {
                    continue;
                }
                let p = self.at(k);
                if !terrain.has(p.x, p.y) {
                    self.spots[k].seen = true;
                    continue;
                }
                let here = terrain.ground(p.x, p.y, from + 0.5);
                if matches!(here.surface, Surface::Water) {
                    self.spots[k].seen = true;
                    continue;
                }
                // (Too steep from here: perhaps not from another side.)
                if (here.height - from).abs() > CLIMB * far {
                    continue;
                }
                let keep = self.half_width + CLEAR;
                let own = p.distance(middle) < OWN;
                let free = own
                    || !self.near[k].iter().any(|&b| {
                        let b = &self.boxes[b as usize];
                        Self::counts(b, here.height) && away(b, p) < keep
                    });
                self.spots[k] = Spot {
                    height: here.height,
                    ground: true,
                    free,
                    seen: true,
                    rough: match here.surface {
                        Surface::Forest => WOODS,
                        Surface::Field => FIELD,
                        Surface::Grass => GRASS,
                        surface if super::paved(surface) => 1.0,
                        _ => ROUGH,
                    },
                    climbs: self.pull.climbs(here.surface),
                };
                next.push_back(k);
            }
        }
    }

    /// Counts the slopes it slides on.
    fn slopes(&mut self) {
        for k in 0..self.spots.len() {
            let (x, z) = (k % SIDE, k / SIDE);
            if !self.spots[k].ground || x + 1 >= SIDE || z + 1 >= SIDE {
                continue;
            }
            let here = self.spots[k];
            let rise = |k: usize| {
                let there = &self.spots[k];
                if there.ground {
                    (there.height - here.height) / CELL
                } else {
                    0.0
                }
            };
            let steep = Vec2::new(rise(k + 1), rise(k + SIDE)).length();
            if steep > here.climbs {
                self.spots[k].rough *= SLIDES;
            }
        }
    }

    /// How far each free spot is from the `seeds` (spots, each with what it counts from the
    /// start), at `each` a metre; and the spot before each on the way there.
    fn far(&self, seeds: &[(usize, f32)], each: f32) -> (Vec<f32>, Vec<u32>) {
        let mut far = vec![f32::INFINITY; self.spots.len()];
        let mut before = vec![u32::MAX; self.spots.len()];
        let mut queue = BinaryHeap::new();
        for &(k, cost) in seeds {
            if self.spots[k].free && cost < far[k] {
                far[k] = cost;
                queue.push(Queued(cost, k as u32));
            }
        }
        while let Some(Queued(cost, k)) = queue.pop() {
            let k = k as usize;
            if cost > far[k] {
                continue;
            }
            for (to, metres) in Self::around(k) {
                if !self.spots[to].free {
                    continue;
                }
                let on = cost + metres * each * self.spots[to].rough;
                if on < far[to] {
                    far[to] = on;
                    before[to] = k as u32;
                    queue.push(Queued(on, to as u32));
                }
            }
        }
        (far, before)
    }

    /// How high the ground is at `p` (m), between the spots' middles; none where one of them
    /// isn't ground.
    fn height(&self, p: Vec2) -> Option<f32> {
        let at = (p - self.origin) / CELL - 0.5;
        let low = at.floor();
        let t = at - low;
        let spot = |x: f32, z: f32| {
            let k = self.index(self.origin + (low + Vec2::new(x, z) + 0.5) * CELL)?;
            let spot = &self.spots[k];
            spot.ground.then_some(spot.height)
        };
        let (a, b) = (spot(0.0, 0.0)?, spot(1.0, 0.0)?);
        let (c, d) = (spot(0.0, 1.0)?, spot(1.0, 1.0)?);
        Some((a + (b - a) * t.x) * (1.0 - t.y) + (c + (d - c) * t.x) * t.y)
    }

    /// How far off the ground (m) the lowest of the box of a car of `shape` is, standing so on
    /// its wheels (below 0: aground, on a bank's edge or a crest under it).
    fn clearance(&self, shape: &Shape, rear: Vec2, forward: Vec2) -> f32 {
        let side = forward.perp();
        let at = |along: f32, across: f32| self.height(rear + forward * along + side * across);
        let wheels = [0.0, shape.wheelbase].map(|along| [at(along, -WHEELS), at(along, WHEELS)]);
        let [[Some(a), Some(b)], [Some(c), Some(d)]] = wheels else {
            // (By a wall: slow, and no bank.)
            return shape.belly;
        };
        let middle = [(a + b) / 2.0, (c + d) / 2.0];
        let roll = (b - a + d - c) / 4.0 / WHEELS;
        let mut least = shape.belly;
        for k in -2..=2 {
            let along = shape.ahead + shape.half.x * k as f32 / 2.0;
            let on = middle[0] + (middle[1] - middle[0]) * along / shape.wheelbase;
            for across in [-shape.half.y, 0.0, shape.half.y] {
                if let Some(ground) = at(along, across) {
                    least = least.min(shape.belly + on + roll * across - ground);
                }
            }
        }
        least
    }

    /// Whether it's off the ground with some to spare.
    fn stands(&self, shape: &Shape, rear: Vec2, forward: Vec2) -> bool {
        self.clearance(shape, rear, forward) > shape.belly * GROUNDED
    }

    /// How much longer a metre takes a car standing so, by what its axles are on.
    fn rough(&self, shape: &Shape, rear: Vec2, forward: Vec2) -> f32 {
        let at = |p: Vec2| self.index(p).map_or(1.0, |k| self.spots[k].rough);
        (at(rear) + at(rear + forward * shape.wheelbase)) / 2.0
    }

    /// What it counts for (s) that the car of `shape` hasn't the grip to move `from` there `to` here
    /// (the rear axle's middle, the way it faces), or not back again: for how much it rises, with a
    /// wheel light on twisted ground.
    fn spins(&self, shape: &Shape, from: (Vec2, Vec2), to: (Vec2, Vec2)) -> f32 {
        let axles = |(rear, forward): (Vec2, Vec2)| {
            let side = forward.perp() * WHEELS;
            [0.0, shape.wheelbase].map(|along| {
                let at = rear + forward * along;
                Some((self.height(at - side)?, self.height(at + side)?))
            })
        };
        let ([Some(a), Some(b)], [Some(c), Some(d)]) = (axles(from), axles(to)) else {
            return 0.0;
        };
        let rise = (c.0 + c.1 + d.0 + d.1 - a.0 - a.1 - b.0 - b.1) / 4.0 / MOVE;
        let twist = ((a.1 - a.0) - (b.1 - b.0)).abs() / (2.0 * WHEELS);
        let grip = [from.0, from.0 + from.1 * shape.wheelbase]
            .into_iter()
            .filter_map(|at| Some(self.spots[self.index(at)?].climbs))
            .fold(1.0, f32::min);
        let most = (grip * (1.0 - twist / TWIST)).max(0.02);
        if rise > most {
            STICKS
        } else if rise < -most {
            NO_RETURN
        } else {
            0.0
        }
    }

    /// Whether there's drivable ground all under the car of `shape` standing so.
    fn carries(&self, shape: &Shape, rear: Vec2, forward: Vec2) -> bool {
        let middle = rear + forward * shape.ahead;
        let side = forward.perp();
        [
            (0.0, 0.0),
            (1.0, 1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ]
        .into_iter()
        .all(|(x, y)| {
            let p = middle + forward * (shape.half.x * x) + side * (shape.half.y * y);
            self.index(p).is_some_and(|k| self.spots[k].ground)
        })
    }

    /// Whether the car of `shape` can stand so, clear of everything by `room` (at its ends and
    /// its sides, m).
    fn fits(&self, shape: &Shape, rear: Vec2, forward: Vec2, room: Vec2) -> bool {
        let middle = rear + forward * shape.ahead;
        let Some(index) = self.index(middle) else {
            return false;
        };
        let height = self.spots[index].height;
        let half = shape.half + room;
        !self.near[index].iter().any(|&b| {
            let b = &self.boxes[b as usize];
            Self::counts(b, height) && overlap(b, middle, forward, half)
        })
    }

    /// The way from `from` (a spot) as `before` leads, straightened where nothing's in between.
    fn led(&self, from: usize, before: &[u32]) -> Vec<Vec2> {
        let mut spots = vec![from];
        while let Some(&k) = before
            .get(*spots.last().unwrap())
            .filter(|k| **k != u32::MAX)
        {
            spots.push(k as usize);
        }
        let open = |a: Vec2, b: Vec2| {
            let pieces = (a.distance(b) / (CELL / 2.0)).ceil().max(1.0) as usize;
            (0..=pieces).all(|i| {
                let p = a.lerp(b, i as f32 / pieces as f32);
                self.index(p).is_some_and(|k| self.spots[k].free)
            })
        };
        let points: Vec<Vec2> = spots.iter().map(|&k| self.at(k)).collect();
        let mut led = vec![points[0]];
        let mut i = 0;
        while i + 1 < points.len() {
            let far = (i + 1..points.len())
                .rev()
                .find(|&j| j == i + 1 || open(points[i], points[j]))
                .unwrap_or(i + 1);
            led.push(points[far]);
            i = far;
        }
        led
    }
}

/// How far `p` is from the box (m; 0 in it).
fn away(b: &Upright, p: Vec2) -> f32 {
    let local = Vec2::from_angle(-b.angle).rotate(p - b.center);
    (local.abs() - b.half).max(Vec2::ZERO).length()
}

/// Whether a rectangle (its middle, the way of its length, half its size) overlaps `b`.
fn overlap(b: &Upright, middle: Vec2, forward: Vec2, half: Vec2) -> bool {
    let axis = Vec2::from_angle(b.angle);
    let between = b.center - middle;
    let (c, s) = (axis.dot(forward).abs(), axis.perp_dot(forward).abs());
    let apart = |along: Vec2, mine: Vec2, theirs: Vec2| {
        let d = Vec2::new(between.dot(along), between.dot(along.perp())).abs();
        let reach = Vec2::new(theirs.x * c + theirs.y * s, theirs.x * s + theirs.y * c);
        d.cmpgt(mine + reach).any()
    };
    !apart(forward, half, b.half) && !apart(axis, b.half, half)
}

/// Whether the car of `shape` standing so (its rear axle's middle, the way it faces) at `height`
/// touches what stands there.
pub fn touches(net: &Net, shape: &Shape, (rear, forward): (Vec2, Vec2), height: f32) -> bool {
    let middle = rear + forward * shape.ahead;
    let mut touched = false;
    for obstacles in [&net.terrain.obstacles, &*net.barriers] {
        obstacles.each_near(middle, shape.half.length(), |b| {
            touched |= Ground::counts(b, height) && overlap(b, middle, forward, shape.half + SPARE);
        });
    }
    touched
}

/// What stands about a place, gathered once for many looks there.
pub struct Standing {
    /// Of each box its middle and how far off a car can touch it (m, squared).
    reach: Vec<(Vec2, f32)>,
    boxes: Vec<Upright>,
}

impl Standing {
    /// What stands within `reach` of `at` (m), for boxes of cars that reach no farther than `car` from their
    /// middles.
    pub fn about(net: &Net, at: Vec2, reach: f32, car: f32) -> Self {
        let near = |b: &&Upright| {
            let far = reach + b.half.length();
            b.center.distance_squared(at) < far * far
        };
        let boxes: Vec<Upright> = [&net.terrain.obstacles, &*net.barriers]
            .into_iter()
            .flat_map(|obstacles| obstacles.near(at, reach))
            .filter(near)
            .copied()
            .collect();
        let reach = (boxes.iter())
            .map(|b| {
                let far = b.half.length() + car + SPARE.length();
                (b.center, far * far)
            })
            .collect();
        Self { reach, boxes }
    }

    /// Whether a car's box (its middle, the way it faces, half its size) at `height` touches any of it.
    pub fn touches(&self, (middle, forward): (Vec2, Vec2), half: Vec2, height: f32) -> bool {
        self.reach.iter().enumerate().any(|(k, (center, reach))| {
            center.distance_squared(middle) < *reach && {
                let b = &self.boxes[k];
                Ground::counts(b, height) && overlap(b, middle, forward, half + SPARE)
            }
        })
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

/// How `at` is come to from the roads by a car `half_width` wide (m, half): where it's on one,
/// there; else over the open ground round it from each road near it; and where there's no way
/// over it, the nearest place on a road.
pub fn entries(net: &Net, at: Vec2, half_width: f32) -> Vec<Entry> {
    let on_road: Vec<Entry> = (net.near(at, 12.0).into_iter())
        .filter(|beside| net.core(beside.on.stretch) && beside.off <= beside.width / 2.0)
        .map(|beside| Entry {
            on: beside.on,
            extra: 0.0,
            apron: Vec::new(),
        })
        .collect();
    if !on_road.is_empty() {
        return on_road;
    }
    let height = net.terrain.ground(at.x, at.y, f32::INFINITY).height;
    let ground = Ground::new(net, (at, height), (half_width, POOR_PULL), &[]);
    let mut entries = Vec::new();
    if let Some(middle) = ground.index(at) {
        let (far, before) = ground.far(&[(middle, 0.0)], 1.0 / APRON);
        for beside in net.near(at, (REACH - 2) as f32 * CELL) {
            if !net.core(beside.on.stretch) {
                continue;
            }
            let stretch = &net.graph.stretches[beside.on.stretch as usize];
            let count = (stretch.length() / CELL).ceil() as usize;
            let best = (0..=count)
                .map(|i| stretch.length() * i as f32 / count as f32)
                .filter_map(|s| {
                    let k = ground.index(stretch.point(s))?;
                    far[k].is_finite().then_some((s, k, far[k]))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2));
            let Some((s, k, extra)) = best else {
                continue;
            };
            let mut apron = ground.led(k, &before);
            apron[0] = stretch.point(s);
            *apron.last_mut().unwrap() = at;
            entries.push(Entry {
                on: OnRoad {
                    stretch: beside.on.stretch,
                    s,
                },
                extra,
                apron,
            });
        }
    }
    entries.sort_by(|a, b| a.extra.total_cmp(&b.extra));
    entries.truncate(ROADS);
    if entries.is_empty() {
        entries.extend(net.nearest(at).map(|beside| Entry {
            on: beside.on,
            extra: 0.0,
            apron: Vec::new(),
        }));
    }
    entries
}

/// How long it takes on along `leg` from `s` (s; infinite: no way on). Where it'd turn round
/// before long, or come to a dead end, that counts more than here.
fn on_from(net: &Net, (pace, to): (&Pace, &ToPlace), tight: &[Turn], leg: Leg, s: f32) -> f32 {
    let time = to.from(net, pace, leg, s);
    let (mut leg, mut s, mut walked) = (leg, s, 0.0);
    while time.is_finite() && walked < NO_TURN {
        if to.straight(net, pace, leg, s).is_some() || to.link(net, pace, leg, s).is_some() {
            break;
        }
        let length = net.graph.stretches[leg.stretch as usize].length();
        walked += if leg.forward { length - s } else { s };
        if walked >= NO_TURN {
            break;
        }
        match to.next(net, pace, leg, &[]) {
            Some(next)
                if next != back(leg)
                    && pace.turns_into(net, leg, next)
                    && !tight.contains(&(leg, next)) =>
            {
                leg = next;
                s = if leg.forward {
                    0.0
                } else {
                    net.graph.stretches[leg.stretch as usize].length()
                };
            }
            _ if walked < TURN_NEAR => return f32::INFINITY,
            _ => return time + LATER,
        }
    }
    time
}

/// A place the search came to: where it stands, how it came there and from which.
struct Place {
    rear: Vec2,
    forward: Vec2,
    back: bool,
    bend: f32,
    cost: f32,
    from: u32,
    /// Moves since the start.
    count: u32,
}

/// The moves by which the car (`pose`, `shape`) comes quickest onto a road going its way to the
/// place, or to the place itself, with the `others` standing there; none if there are none (or
/// too long a search). The turns in `tight` it can't take in one. `held`: something keeps it from
/// moving that way (back, or on), so its first move is the other way.
pub fn plan(
    net: &Net,
    (pace, to): (&Pace, &ToPlace),
    (pose, shape): (&Pose, &Shape),
    others: &[Other],
    tight: &[Turn],
    held: Option<bool>,
) -> Option<Moves> {
    plan_past(net, (pace, to), (pose, shape), (others, &[]), tight, held)
}

/// Whether one of the `jam` stands close ahead of a car there (its middle), going `way` along a
/// road so wide (m).
pub fn jammed((at, way): (Vec2, Vec2), width: f32, jam: &[Other]) -> bool {
    jam.iter().any(|car| {
        let to = car.at - at;
        (0.0..JAMMED).contains(&to.dot(way))
            && to.perp_dot(way).abs() < width / 2.0 + car.half_width
    })
}

/// `plan`, not onto a road close behind one of the `jam`: the traffic among the `others` standing
/// there in a queue.
pub fn plan_past(
    net: &Net,
    (pace, to): (&Pace, &ToPlace),
    (pose, shape): (&Pose, &Shape),
    (others, jam): (&[Other], &[Other]),
    tight: &[Turn],
    held: Option<bool>,
) -> Option<Moves> {
    let middle = pose.rear + pose.forward * shape.middle;
    let ground = Ground::new(
        net,
        (middle, pose.height),
        (shape.half.y, shape.pull),
        others,
    );
    // The roads near: which stretches run over each spot, and how long it takes on from there.
    let mut roads: Vec<Vec<(u32, f32)>> = vec![Vec::new(); ground.spots.len()];
    let mut seeds: Vec<(usize, f32)> = Vec::new();
    // (Which way it's to face there; none at the place.)
    let mut faces: HashMap<usize, (f32, Vec2)> = HashMap::default();
    for beside in net.near(middle, REACH as f32 * CELL) {
        let stretch = &net.graph.stretches[beside.on.stretch as usize];
        let count = (stretch.length() / (CELL / 2.0)).ceil() as usize;
        for i in 0..=count {
            let s = stretch.length() * i as f32 / count as f32;
            let p = stretch.point(s);
            if p.distance(middle) > REACH as f32 * CELL {
                continue;
            }
            let on = OnRoad {
                stretch: beside.on.stretch,
                s,
            };
            let times = [false, true].map(|forward| {
                let leg = Leg {
                    stretch: on.stretch,
                    forward,
                };
                on_from(net, (pace, to), tight, leg, s)
            });
            let time = times[0].min(times[1]);
            if !time.is_finite() {
                continue;
            }
            let way = stretch.way(s);
            let way = if times[1] <= times[0] { way } else { -way };
            let side = (net.width(on) / 2.0 - shape.half.y - INSIDE).max(MIDDLE);
            let normal = stretch.way(s).perp();
            let across = (side / (CELL / 2.0)).ceil() as i32;
            for j in -across..=across {
                let p = p + normal * side * j as f32 / across as f32;
                let Some(k) = ground.index(p) else {
                    continue;
                };
                // (Not a road under the bridge it's on.)
                if !ground.spots[k].ground || !net.is_at(on, ground.spots[k].height) {
                    continue;
                }
                seeds.push((k, time));
                let face = faces.entry(k).or_insert((time, way));
                if time < face.0 {
                    *face = (time, way);
                }
                match roads[k]
                    .iter_mut()
                    .find(|(stretch, _)| *stretch == on.stretch)
                {
                    // (The place along it nearest the spot's middle.)
                    Some((_, was)) => {
                        let spot = ground.at(k);
                        if stretch.point(s).distance(spot) < stretch.point(*was).distance(spot) {
                            *was = s;
                        }
                    }
                    None => roads[k].push((on.stretch, s)),
                }
            }
        }
    }
    let place = to.place().and_then(|at| ground.index(at));
    seeds.extend(place.map(|k| (k, 0.0)));
    if let Some(k) = place {
        faces.insert(k, (0.0, Vec2::ZERO));
    }
    let (far, before) = ground.far(&seeds, 1.0 / FORWARD);
    // Which way it's to face where the way from each spot comes out (nearest first, so the spot
    // before is known).
    let mut nearest: Vec<u32> = (0..far.len() as u32)
        .filter(|&k| far[k as usize].is_finite())
        .collect();
    nearest.sort_by(|&a, &b| far[a as usize].total_cmp(&far[b as usize]).then(a.cmp(&b)));
    let mut face = vec![Vec2::ZERO; far.len()];
    for k in nearest {
        let k = k as usize;
        face[k] = match before[k] {
            u32::MAX => faces.get(&k).map_or(Vec2::ZERO, |face| face.1),
            before => face[before as usize],
        };
    }
    // (Only the way to the road is what's left of the moves.)
    let least_time = (seeds.iter()).fold(f32::INFINITY, |least, (_, time)| least.min(*time));
    // From where a car stands, how long on: onto a road there, or at the place.
    let done = |rear: Vec2, forward: Vec2, moving_back: bool, count: u32| {
        let at = rear + forward * shape.middle;
        if to.place().is_some_and(|place| at.distance(place) < THERE) {
            return Some((None, 0.0));
        }
        if moving_back && count > 0 {
            return None;
        }
        let k = ground.index(at)?;
        // (Not right before a gate it isn't lined up for.)
        let clear = || {
            ON.iter()
                .all(|&on| ground.fits(shape, rear + forward * on, forward, ROOM))
        };
        if roads[k].is_empty() || count > 0 && !clear() {
            return None;
        }
        (roads[k].iter())
            .filter_map(|&(index, s)| {
                let stretch = &net.graph.stretches[index as usize];
                let way = stretch.way(s);
                // (Exactly there along it, from the spot's.)
                let s = (s + (at - stretch.point(s)).dot(way)).clamp(0.0, stretch.length());
                let way = stretch.way(s);
                let leg = Leg {
                    stretch: index,
                    forward: way.dot(forward) > 0.0,
                };
                let off = (at - stretch.point(s)).perp_dot(way).abs();
                let width = net.width(OnRoad { stretch: index, s });
                let side = width / 2.0 - shape.half.y - INSIDE;
                let on = way * way.dot(forward).signum();
                let aligned = way.dot(forward).abs() > ALIGNED
                    && off <= side.max(MIDDLE)
                    && !jammed((at, on), width, jam);
                aligned.then(|| (Some((leg, s)), on_from(net, (pace, to), tight, leg, s)))
            })
            .filter(|(_, time)| time.is_finite())
            .min_by(|a, b| a.1.total_cmp(&b.1))
    };
    let radius = shape.radius * WIDER;
    let key = |rear: Vec2, forward: Vec2, back: bool| {
        let at = ((rear - ground.origin) / SAME).floor().as_ivec2();
        let angle = crate::maths::atan2(forward.y, forward.x) / ALIKE;
        let bins = (std::f32::consts::TAU / ALIKE).round() as i32;
        (at.x, at.y, (angle.round() as i32).rem_euclid(bins), back)
    };
    // (Out of a brook or off a wall's top it goes as it can.)
    let firm = ground.carries(shape, pose.rear, pose.forward);
    let search = |(eager, turns): (f32, f32)| -> Option<(f32, u32, Option<Onto>, Vec<Place>)> {
        let mut places = vec![Place {
            rear: pose.rear,
            forward: pose.forward,
            back: false,
            bend: 0.0,
            cost: 0.0,
            from: u32::MAX,
            count: 0,
        }];
        let mut best: HashMap<(i32, i32, i32, bool), f32> = HashMap::default();
        let mut queue = BinaryHeap::from([Queued(0.0, 0)]);
        // The best end so far: what it comes to in all, the place, and the leg.
        let mut end: Option<(f32, u32, Option<Onto>)> = None;
        while let Some(Queued(reckoned, i)) = queue.pop() {
            if end.is_some_and(|(cost, ..)| reckoned >= cost) || places.len() > MOST {
                break;
            }
            let place = &places[i as usize];
            let (rear, forward, was_back, bend, cost, count) = (
                place.rear,
                place.forward,
                place.back,
                place.bend,
                place.cost,
                place.count,
            );
            if best
                .get(&key(rear, forward, was_back))
                .is_some_and(|&least| least < cost)
            {
                continue;
            }
            if (held.is_none() || count > 0)
                && let Some((onto, time)) = done(rear, forward, was_back, count)
                && end.is_none_or(|(cost_so_far, ..)| cost + time < cost_so_far)
            {
                end = Some((cost + time, i, onto));
            }
            // (Out of what it stands against already, as it stands.)
            let room = match count {
                0 => Vec2::splat(0.03),
                1 => ROOM / 2.0,
                _ => ROOM,
            };
            for going_back in [false, true] {
                if count == 0 && held == Some(going_back) {
                    continue;
                }
                let sign = if going_back { -1.0 } else { 1.0 };
                for share in BENDS {
                    let turn = share / radius * MOVE * sign;
                    let mut fits = true;
                    let (mut p, mut f) = (rear, forward);
                    for part in 1..=PLACES {
                        let part = part as f32 / PLACES as f32;
                        (p, f) = arc(rear, forward, turn * part, MOVE * part * sign);
                        if !ground.fits(shape, p, f, room) || firm && !ground.carries(shape, p, f) {
                            fits = false;
                            break;
                        }
                    }
                    if !fits {
                        continue;
                    }
                    let sticks = if ground.stands(shape, p, f) {
                        ground.spins(shape, (rear, forward), (p, f))
                    } else {
                        STICKS
                    };
                    let Some(k) = ground.index(p + f * shape.middle) else {
                        continue;
                    };
                    let each = 1.0 / if going_back { BACK } else { FORWARD };
                    let changed = count > 0 && going_back != was_back || count == 0 && going_back;
                    let next = cost
                        + MOVE * each * ground.rough(shape, p, f)
                        + if changed { CHANGE } else { 0.0 }
                        + 0.05 * (share - bend).abs()
                        + sticks;
                    let turn = if face[k] == Vec2::ZERO {
                        0.0
                    } else {
                        crate::maths::acos(face[k].dot(f).clamp(-1.0, 1.0)) * radius / FORWARD
                    };
                    let on = next + least_time + (far[k] - least_time) * eager + turns * turn;
                    if !on.is_finite() || end.is_some_and(|(cost, ..)| on >= cost) {
                        continue;
                    }
                    let least = best.entry(key(p, f, going_back)).or_insert(f32::INFINITY);
                    if next >= *least {
                        continue;
                    }
                    *least = next;
                    places.push(Place {
                        rear: p,
                        forward: f,
                        back: going_back,
                        bend: share,
                        cost: next,
                        from: i,
                        count: count + 1,
                    });
                    queue.push(Queued(on, places.len() as u32 - 1));
                }
            }
        }
        end.map(|(time, last, onto)| (time, last, onto, places))
    };
    let found = EAGER.into_iter().find_map(search);
    let (time, last, onto, places) = found?;
    let mut chain = vec![last];
    while places[*chain.last().unwrap() as usize].from != u32::MAX {
        chain.push(places[*chain.last().unwrap() as usize].from);
    }
    chain.reverse();
    let mut runs: Vec<Run> = Vec::new();
    for pair in chain.windows(2) {
        let (a, b) = (&places[pair[0] as usize], &places[pair[1] as usize]);
        if runs.last().is_none_or(|run| run.back != b.back) {
            runs.push(Run {
                back: b.back,
                points: vec![(a.rear, a.forward)],
            });
        }
        let sign = if b.back { -1.0 } else { 1.0 };
        let points = &mut runs.last_mut().unwrap().points;
        for part in 1..=PLACES {
            let part = part as f32 / PLACES as f32;
            let turn = b.bend / radius * MOVE * sign;
            points.push(arc(a.rear, a.forward, turn * part, MOVE * part * sign));
        }
    }
    Some(Moves { runs, onto, time })
}

/// From `rear` facing `forward`, `metres` on along an arc turning by `turn` (rad, positive to
/// the left as the driver sees it: against the map's x to z).
fn arc(rear: Vec2, forward: Vec2, turn: f32, metres: f32) -> (Vec2, Vec2) {
    let rotated = |by: f32| {
        let (sin, cos) = crate::maths::sin_cos(-by);
        Vec2::new(
            forward.x * cos - forward.y * sin,
            forward.x * sin + forward.y * cos,
        )
    };
    // (The chord, a hair longer than it is.)
    (rear + rotated(turn / 2.0) * metres, rotated(turn))
}
