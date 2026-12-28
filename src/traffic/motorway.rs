//! Lanes on the motorway's carriageways (one-way roads of two lanes or more; user's
//! decisions: drivers drive their speed in the right lane, overtake a slower one in the
//! lane to its left and go back right).
//!
//! A driver on a carriageway is in one of its lanes (`Lanes::lane`: 0 the through lane,
//! the right one; 1 and on those left of it; -1 the merge or exit lane's path, which is
//! the through lane where that lane is closed). Its path stays where it is (the through
//! lane, or the merge or exit lane where `choices` takes it there); its lane is an offset
//! on top of it, as the overtaking offset on two-way roads (`Driver::front`), worked out
//! from the lanes beside the path at each point (`Path::beside`), so it follows the lanes
//! where they move. A change moves it over along the way it drives, never with time
//! (`Lanes::advance`), over the distance it covers in `Temperament::change` seconds at
//! the speed it starts at, in the overtaking's shape (`overtaking::ease`: level and
//! straight at both ends), so its body (the rear axle dragged after the front one) points
//! where it goes, and nothing moves it sideways while it stands but squeezing out past
//! something standing (`SQUEEZE`). It signals, and while changing keeps its distance to
//! what reaches into the line it'll drive along (`Lanes::ahead`), as passing does, and to
//! what's in the lane it leaves until it's `CLEAR` of it (`Lanes::leaving`): following
//! what's there for all of the move, it slowed behind something standing there, and so
//! moved over ever slower.
//!
//! Every `LOOK` it decides whether to change by MOBIL (Kesting, Treiber, Helbing 2007),
//! with the intelligent driver model's accelerations: a change is safe if the new follower
//! wouldn't have to brake harder than the driver's `Temperament::safe` (and neither car is
//! beside it), and worth it if it gains more than `Temperament::threshold` plus what it
//! costs the others times its `Temperament::politeness` (asymmetric, as Kesting's rule for
//! keeping right: moving left what the new follower loses, moving right what the old one
//! gains); keeping right is a bias (`Temperament::keep`) for the lane to the right. No overtaking on the right (German
//! rules, an assumption): above `V_CRIT` a driver doesn't pass a slower one in the lane
//! to its left, it keeps its distance to it as to its own leader (`left_leader`). Players'
//! cars count by where they are and how fast they go; nobody counts on them braking.

use crate::maths;
use bevy::prelude::*;

use super::network::{Across, LaneChoice, Leg, MOST_LEFT, Network};
use super::{
    Driver, Path, Temperament, Vehicle,
    overtaking::{ease, left},
};

/// How often a driver looks whether to change lanes (s), and how long it stays in a lane
/// after a change before looking again (s).
const LOOK: f32 = 0.5;
const SETTLE: f32 = 3.0;
/// Below this speed a driver may pass a slower one on its left (m/s; 60 km/h: queues).
pub(super) const V_CRIT: f32 = 60.0 / 3.6;
/// A car is in a lane if its middle is this near the lane's (m), so one between two lanes
/// is in both.
const BAND: f32 = 2.2;
/// The cars a driver looks at to change lanes: this far ahead and behind (m), and ahead
/// as far as it goes in this long at least (s: a fast one moving back right saw nothing
/// of a slow car beyond, then closed on it at 100 km/h more and braked hard).
const SEE_AHEAD: f32 = 150.0;
const SEE_BEHIND: f32 = 120.0;
const SEE_TIME: f32 = 7.0;
/// A change wants at least this gap to the car ahead and behind in the lane it goes to
/// (m, bumper to bumper), and the lane to go on this long at its speed (s).
const LEAST_GAP: f32 = 2.0;
const LANE_AHEAD: f32 = 4.0;
/// A change is as long as `Temperament::change` at the speed it starts at, but no less
/// than at this speed (m/s). Standing, squeezing out past something standing, it goes on
/// by this share a second. It keeps its distance to what's in the lane it leaves too
/// until it's this far out of it (m: its body clear of one there, with the rear dragged
/// inside the front's line).
const CHANGE_SPEED: f32 = 5.0;
const SQUEEZE: f32 = 0.05;
const CLEAR: f32 = 2.5;
/// A car farther than this from the lanes behind a driver isn't on its carriageway (m);
/// it's placed beside them as far as this beyond their ends too (the corner between).
const OFF_LANE: f32 = 15.0;
const RUN_ON: f32 = 8.0;
/// A merge or exit lane counts as open from this much open on (0 to 1): a merging driver
/// waits where its lane starts closing.
const OPEN: f32 = 0.95;
/// A driver whose route leaves the carriageway this far ahead keeps to the right and goes
/// into the exit lane (m); this near it lets the car it moves in front of brake twice as
/// hard; this near, still not in the exit lane, it moves over whatever (m).
const EXIT_REACH: f32 = 1000.0;
const LATE_EXIT: f32 = 150.0;
const FORCE_EXIT: f32 = 40.0;
/// Waiting at the end of the merge lane, after each this long it lets the car it moves in
/// front of brake as hard once more as it would at first (s).
const MERGE_PATIENCE: f32 = 10.0;
/// How far ahead a driver in the merge lane sees where it closes (m).
const MERGE_SEE: f32 = 500.0;
/// A merge lane closing over less than this is closed by a short taper (m; mostly a
/// mapped bridge's end cutting it short), and a lane this little open (0 to 1) is
/// closed. Where a short taper closes it a merging driver's change ends at least this far
/// before the taper (m), over its `Temperament::change` or as little as this long at the
/// speed it sets off at (s: moving across at some 2.2 m/s at most).
const SHORT_TAPER: f32 = 20.0;
const CLOSED: f32 = 0.05;
const MERGE_ROOM: f32 = 5.0;
const MERGE_CHANGE: f32 = 3.2;
/// What a change it must make (merging, to the exit) gains on top (m/s²).
const MUST: f32 = 2.0;
/// Drivers this polite or more (`Temperament::politeness`) move left for someone merging
/// (or coming up a ramp to) up to this far ahead of them or beside (m), as if that gained
/// them this (m/s²).
const POLITE: f32 = 0.4;
const COURTESY_AHEAD: f32 = 80.0;
/// ... and no farther to its right than this (m: on a ramp beside the carriageway).
const COURTESY_SIDE: f32 = 40.0;
const COURTESY: f32 = 0.6;

/// The lanes indexed from -1 (`Lanes::lane`).
const LANES: usize = MOST_LEFT + 2;

/// A driver's lane on a carriageway, and the change it's making.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lanes {
    /// -1 the merge or exit lane's path, 0 the through lane, 1 and on those to its left.
    pub lane: i8,
    /// Changing from this lane, this far over (0 to 1), over this much of the way (m).
    pub change: Option<(i8, f32)>,
    pub span: f32,
    /// How long until it looks again (s).
    pub look: f32,
    /// In the merge lane going on to where it closes, and how long it's stood there (s).
    pub merging: bool,
    pub waited: f32,
}

impl Lanes {
    pub fn new(lane: i8) -> Self {
        Self {
            lane,
            change: None,
            span: 1.0,
            look: LOOK,
            merging: false,
            waited: 0.0,
        }
    }

    /// Off into lane `to`, going `v` with `temper`.
    fn start(&mut self, to: i8, v: f32, temper: &Temperament) {
        self.change = Some((self.lane, 0.0));
        self.span = temper.change * v.max(CHANGE_SPEED);
        self.lane = to;
    }

    /// On with the change it's making, `distance` further along the way (m); standing
    /// (`stuck`), squeezing out past something standing, by `SQUEEZE` of it a second for
    /// `dt` (as a pass does, `overtaking::CREEP`).
    pub fn advance(&mut self, distance: f32, stuck: bool, dt: f32) {
        if let Some((from, t)) = self.change {
            let creep = if stuck { SQUEEZE * dt } else { 0.0 };
            let t = t + (distance / self.span.max(0.1)).max(creep);
            self.change = (t < 1.0).then_some((from, t));
            if self.change.is_none() {
                self.look = SETTLE;
            }
        }
    }

    /// The indicators it shows: the side it's moving to, or merging, left.
    pub fn indicators(&self) -> Option<[bool; 2]> {
        if self.merging {
            return Some([true, false]);
        }
        let (from, _) = self.change?;
        Some([self.lane > from, self.lane < from])
    }

    /// How far left of the path it drives at a point where the lanes beside are `across`
    /// and the path is `own` left of the through lane (m).
    pub fn offset(&self, (across, own): (Across, f32)) -> f32 {
        let to = middle(&across, self.lane);
        let at = match self.change {
            Some((from, t)) => {
                let from = middle(&across, from);
                from + (to - from) * ease(t)
            }
            None => to,
        };
        at - own
    }

    /// How far left it still moves, changing lanes where the lanes beside are `across` (m).
    pub fn still_to_move(&self, across: Across) -> f32 {
        self.change.map_or(0.0, |(from, t)| {
            (1.0 - ease(t)) * (middle(&across, self.lane) - middle(&across, from))
        })
    }

    /// The lane it's leaving while it isn't `CLEAR` of it yet, where the lanes beside are
    /// `across`.
    pub fn leaving(&self, across: Across) -> Option<i8> {
        let (from, t) = self.change?;
        let moved = ease(t) * (middle(&across, self.lane) - middle(&across, from)).abs();
        (moved < CLEAR).then_some(from)
    }

    /// How far left of the path it'll be at the path's point `k`, its front axle `along`
    /// the path now (m): in its lane, or where the change it's making will have it there
    /// (what it keeps its distance to is what reaches into that line, as passing).
    pub fn ahead(&self, path: &Path, k: usize, along: f32) -> f32 {
        let (Some(across), Some(&own)) = (path.beside.get(k), path.own.get(k)) else {
            return 0.0;
        };
        let to = middle(across, self.lane);
        let at = match self.change {
            Some((from, t)) => {
                let t = t + (path.at[k] - along) / self.span.max(0.1);
                let from = middle(across, from);
                from + (to - from) * ease(t)
            }
            None => to,
        };
        at - own
    }
}

/// How far left of the through lane lane `lane`'s middle is (m); a lane left of those
/// there, a lane's width farther on.
pub(super) fn middle(across: &Across, lane: i8) -> f32 {
    match lane {
        i8::MIN..=-1 => across.swap,
        0 => 0.0,
        n => {
            let n = n as usize;
            let left = usize::from(across.left);
            if n <= left {
                across.lefts[n - 1]
            } else {
                let last = if left == 0 {
                    0.0
                } else {
                    across.lefts[left - 1]
                };
                last + (n - left) as f32 * crate::lanes::LANE
            }
        }
    }
}

/// How far left of the path lane `lane`'s middle is at the path's point `k` (m).
pub(super) fn lane_offset(path: &Path, lane: i8, k: usize) -> f32 {
    match (path.beside.get(k), path.own.get(k)) {
        (Some(across), Some(&own)) => middle(across, lane) - own,
        _ => 0.0,
    }
}

/// The intelligent driver model's acceleration for a driver of temperament `temper` going
/// `v` and liking `wanted`, behind `leader` (its gap and speed), if any.
pub(super) fn idm(temper: &Temperament, v: f32, wanted: f32, leader: Option<(f32, f32)>) -> f32 {
    let mut a = temper.acceleration * (1.0 - maths::powi(v / wanted.max(0.1), 4));
    if let Some((gap, speed)) = leader {
        a -= temper.acceleration * maths::powi(temper.wanted_gap(v, speed) / gap.max(0.1), 2);
    }
    a.max(-20.0)
}

/// The nearest car ahead and behind in each lane (-1 first): which, its gap (bumper to
/// bumper, m) and its speed along the path; and whether one is beside the driver
/// (overlapping it along the way).
#[derive(Default)]
struct Around {
    ahead: [Option<(usize, f32, f32)>; LANES],
    behind: [Option<(usize, f32, f32)>; LANES],
    beside: [Option<usize>; LANES],
}

impl Around {
    /// What's around `vehicles[me]`, whose front axle is `along` the path (`wheelbase`
    /// ahead of its rear one), in the lanes there (the merge or exit lane where it's
    /// open); behind it, lanes on the arc the path bends on ahead.
    fn of(
        network: &Network,
        driver: &Driver,
        path: &Path,
        (vehicles, me): (&[Vehicle], usize),
        wheelbase: f32,
    ) -> Self {
        let mut around = Around::default();
        let mine = &vehicles[me];
        let along = driver.along;
        let centre = along - wheelbase / 2.0;
        let first = path.at.partition_point(|&a| a <= along);
        let (point, direction) = path.point(centre);
        // Behind it, the through lanes of the leg it's on and the carriageway's legs before
        // it as far as it looks (the lanes are along them; its path may be moving over,
        // out of a merge lane): each with how far along it the driver's middle is.
        let mut leg = driver.route[0];
        let mut here = driver.start + centre;
        let mut back = vec![(leg, here)];
        while here < SEE_BEHIND && back.len() < 8 {
            let node = network.start(leg);
            let Some(before) = (network.nodes[node as usize].edges.iter())
                .filter(|&&e| e != leg.edge && network.edges[e as usize].carriageway)
                .map(|&edge| Leg {
                    edge,
                    forward: network.edges[edge as usize].ends[1] == node,
                })
                .find(|&before| network.legal(before))
            else {
                break;
            };
            let lane = network.lane(before);
            here += lane.length();
            back.push((before, here));
            leg = before;
        }
        let across = (path.beside(centre).0, 0.0);
        let see = SEE_AHEAD.max(driver.speed * SEE_TIME);
        for (j, other) in vehicles.iter().enumerate() {
            if j == me
                || other.realm != mine.realm
                || other.at.distance_squared(mine.at) > see * see
            {
                continue;
            }
            // Along the path from the driver's middle, left of it, the lanes there.
            let to = other.at - point;
            let mut placed = None;
            if to.dot(direction) >= 0.0 {
                for k in first.saturating_sub(1)..path.points.len().saturating_sub(1) {
                    let start = path.at[k] - centre;
                    if start > see {
                        break;
                    }
                    let d = path.points[k + 1] - path.points[k];
                    let t = (other.at - path.points[k]).dot(d) / d.length_squared().max(1e-6);
                    let slack = 1.0 / d.length().max(1e-3);
                    if t < -slack || t > 1.0 + slack {
                        continue;
                    }
                    let q = path.points[k] + d * t;
                    if !other.on(path.height_at(k, t.clamp(0.0, 1.0))) {
                        continue;
                    }
                    let x = start + t * (path.at[k + 1] - path.at[k]);
                    let side = left(d.normalize_or_zero()).dot(other.at - q);
                    let lanes = (path.beside.get(k).copied(), path.own.get(k).copied());
                    if let (Some(across), Some(own)) = lanes {
                        placed = Some((x, side, (across, own), d.normalize_or_zero()));
                    }
                    break;
                }
            }
            let (x, side, (across, own), along_dir) = match placed {
                Some(p) => p,
                None => {
                    // Where it is beside the through lanes behind.
                    let Some((x, side, d)) = (back.iter())
                        .filter_map(|&(leg, at)| beside_leg(network, leg, other).map(|b| (b, at)))
                        .min_by(|a, b| a.0.0.total_cmp(&b.0.0))
                        .map(|((_, s, side, d), at)| (s - at, side, d))
                    else {
                        continue;
                    };
                    if x < -SEE_BEHIND {
                        continue;
                    }
                    (x, side, across, d)
                }
            };
            let speed = other.velocity.dot(along_dir);
            let reach = other.half_length + mine.half_length;
            for lane in -1..=(across.left as i8) {
                if lane < 0 && across.open < 0.5 {
                    continue;
                }
                // Where it is, and where it's moving to changing lanes; and a lane it's
                // leaving until it's `CLEAR` of it, as it keeps its distance there itself
                // (counted out at `BAND`, one merging in 8 m ahead of it had it brake at
                // 17 m/s²).
                let mid = middle(&across, lane) - own;
                let near = |side: f32| (side - mid).abs() <= BAND;
                let leaving = other.changing * (side - mid) > 0.0 && (side - mid).abs() < CLEAR;
                if !near(side) && !near(side + other.changing) && !leaving {
                    continue;
                }
                let i = (lane + 1) as usize;
                if x.abs() < reach {
                    around.beside[i] = Some(j);
                } else if x > 0.0 {
                    let gap = x - reach;
                    if around.ahead[i].is_none_or(|(_, g, _)| gap < g) {
                        around.ahead[i] = Some((j, gap, speed));
                    }
                } else {
                    let gap = -x - reach;
                    if around.behind[i].is_none_or(|(_, g, _)| gap < g) {
                        around.behind[i] = Some((j, gap, speed));
                    }
                }
            }
        }
        around
    }

    fn ahead(&self, lane: i8) -> Option<(usize, f32, f32)> {
        self.ahead[(lane + 1) as usize]
    }

    fn behind(&self, lane: i8) -> Option<(usize, f32, f32)> {
        self.behind[(lane + 1) as usize]
    }
}

/// Where `p` is beside `lane` (projected on it, or on it run on straight up to
/// `RUN_ON` beyond its ends, if within `OFF_LANE`): how far from it, how far along it, how
/// far left of it (m), and the lane's direction there.
fn beside_lane(lane: &super::network::Lane, p: Vec2) -> Option<(f32, f32, f32, Vec2)> {
    let mut best: Option<(f32, f32, f32, Vec2)> = None;
    let last = lane.points.len().saturating_sub(2);
    for k in 0..=last {
        let d = lane.points[k + 1] - lane.points[k];
        let length = d.length().max(1e-3);
        let t = (p - lane.points[k]).dot(d) / (length * length);
        let low = if k == 0 { -RUN_ON / length } else { 0.0 };
        let high = if k == last {
            1.0 + RUN_ON / length
        } else {
            1.0
        };
        let slack = 1.0 / length;
        if t < low - slack || t > high + slack {
            continue;
        }
        let q = lane.points[k] + d * t;
        let far = q.distance(p);
        if far < OFF_LANE && best.is_none_or(|b| far < b.0) {
            let direction = d.normalize_or_zero();
            best = Some((
                far,
                lane.at[k] + t * d.length(),
                left(direction).dot(p - q),
                direction,
            ));
        }
    }
    best
}

/// Where `other` is beside `leg`'s through lane (`beside_lane`), if it's on that road (not
/// on another level, `Vehicle::on`).
fn beside_leg(network: &Network, leg: Leg, other: &Vehicle) -> Option<(f32, f32, f32, Vec2)> {
    beside_lane(network.lane(leg), other.at).filter(|b| other.on(network.height(leg, b.1)))
}

/// How a car we don't know the mind of drives, for MOBIL: a middling driver (liking at
/// least what it goes and the limit).
fn someone() -> Temperament {
    Temperament::keen(1.0)
}

/// How far ahead of the front axle along its path a driver's route leaves the carriageway
/// for a slip road (where the ramp's lane begins on the path, m), if it does.
fn exit_ahead(network: &Network, driver: &Driver, path: &Path) -> Option<f32> {
    let edges = &network.edges;
    let slip = |leg: Leg| edges[leg.edge as usize].single && edges[leg.edge as usize].oneway != 0;
    (1..driver.route.len().min(path.legs.len()))
        .find(|&i| slip(driver.route[i]) && edges[driver.route[i - 1].edge as usize].carriageway)
        .map(|i| path.legs[i].0 - driver.along)
}

/// Where the merge lane a driver is in closes ahead (it starts narrowing), along its path
/// from the front axle (m), if it does within `MERGE_SEE`.
fn merge_end(path: &Path, along: f32) -> Option<f32> {
    let first = path.at.partition_point(|&a| a <= along);
    (first..path.points.len())
        .take_while(|&k| path.at[k] < along + MERGE_SEE)
        .find(|&k| path.beside[k].open < OPEN)
        .map(|k| path.at[k] - along)
}

/// Whether the merge lane a driver is in, starting to close `end` ahead along its path
/// from the front axle (`merge_end`), closes over less than `SHORT_TAPER`.
fn short_taper(path: &Path, along: f32, end: f32) -> bool {
    let first = path.at.partition_point(|&a| a <= along + end);
    (first..path.points.len())
        .take_while(|&k| path.at[k] < along + end + SHORT_TAPER)
        .any(|k| path.beside[k].open < CLOSED)
}

/// Where a slip road joins a carriageway with no merge lane mapped (`choices` takes its
/// through lane on), a driver coming up it gives way as at a give-way line (`bare_join`'s
/// line, before its path comes near the through lane): it goes once, when it would come
/// into the lane (`JOIN_IN` past the line) at the speed it gets up to by then, no one
/// there would have it brake harder than its `Temperament::safe` behind them, nor anyone
/// have to behind it (others count as `someone`); the longer it's stood waiting, the
/// harder it lets them brake (`MERGE_PATIENCE`), so nobody waits for good. Where it must
/// wait, how far its front bumper is from the line (m), while it can still stop there
/// (braking up to `JOIN_BRAKING` times its comfortable braking).
pub(super) fn join(
    network: &Network,
    driver: &mut Driver,
    path: &Path,
    (vehicles, me): (&[Vehicle], usize),
    wheelbase: f32,
    allowed: f32,
    dt: f32,
) -> Option<f32> {
    let Some((join, line)) = bare_join(network, &driver.route, path) else {
        driver.join_waited = 0.0;
        return None;
    };
    let mine = &vehicles[me];
    let v = driver.speed;
    let temper = driver.temper;
    let overhang = mine.half_length - wheelbase / 2.0;
    let to_join = join - driver.along;
    let to_line = line - driver.along - overhang;
    // Past the line (set down there, or going), it can still stop short of the lane.
    let hard = 2.0 * JOIN_BRAKING * temper.braking;
    let hold = to_line.max((v * v / hard).min(to_line + JOIN_IN / 2.0));
    if to_join > JOIN_SEE || to_line + JOIN_IN / 2.0 < 0.0 {
        return None;
    }
    if v < super::CRAWLING {
        driver.join_waited += dt;
    }
    // When it comes into the through lane (`JOIN_IN` past its line), and how fast.
    let into_lane = (line + JOIN_IN - driver.along).max(0.0);
    let a = temper.acceleration.max(super::MERGE_ACCELERATION);
    let t = ((v * v + 2.0 * a * into_lane).sqrt() - v) / a;
    let at = (v + a * t).min(allowed);
    // The carriageway's through lane, on along the route and back as far as it looks:
    // each lane with where it starts from the join (m).
    let into = driver.route[1];
    let mut lanes = vec![(into, 0.0)];
    let mut far = 0.0;
    for &leg in driver.route.iter().skip(2) {
        far += network.lane(lanes.last().unwrap().0).length();
        if !network.edges[leg.edge as usize].carriageway || far > SEE_AHEAD {
            break;
        }
        lanes.push((leg, far));
    }
    let (mut leg, mut back) = (into, 0.0);
    while back < JOIN_BEHIND && lanes.len() < 16 {
        let node = network.start(leg);
        let Some(before) = (network.nodes[node as usize].edges.iter())
            .filter(|&&e| e != leg.edge && network.edges[e as usize].carriageway)
            .map(|&edge| Leg {
                edge,
                forward: network.edges[edge as usize].ends[1] == node,
            })
            .find(|&before| network.legal(before))
        else {
            break;
        };
        back -= network.lane(before).length();
        lanes.push((before, back));
        leg = before;
    }
    // Where along the through lane from the join that is.
    let (point, u) = (
        network.lane(into).point(0.0),
        network.lane(into).direction(0.0),
    );
    let entering = (path.point(line + JOIN_IN).0 - point).dot(u);
    let safe = temper.safe * (1.0 + driver.join_waited / MERGE_PATIENCE);
    let clear = vehicles.iter().enumerate().all(|(j, other)| {
        if j == me || other.realm != mine.realm {
            return true;
        }
        // Where it is along the through lane from the join, and how far left of it.
        let Some((x, side, u)) = (lanes.iter())
            .filter_map(|&(leg, at)| beside_leg(network, leg, other).map(|b| (b, at)))
            .min_by(|a, b| a.0.0.total_cmp(&b.0.0))
            .map(|((_, s, side, u), at)| (s + at - entering, side, u))
        else {
            return true;
        };
        let speed = other.velocity.dot(u);
        if side.abs() > BAND || !(-JOIN_BEHIND..SEE_AHEAD).contains(&x) || speed < 0.0 {
            return true;
        }
        let reach = other.half_length + mine.half_length;
        let x = x + speed * t;
        if x.abs() < reach + LEAST_GAP {
            return false;
        }
        if x > 0.0 {
            idm(&temper, at, allowed, Some((x - reach, speed))) >= -safe
        } else {
            idm(&someone(), speed, speed, Some((-x - reach, at))) >= -safe
        }
    });
    let can_stop = v * v / hard <= hold;
    (!clear && can_stop).then_some(hold)
}

/// Where a route on a slip road (its first leg) joins a carriageway with no merge lane
/// (`choices` takes the through lane on), along its path (m), and the line before it
/// where the path is still `JOIN_CLEAR` off the through lane's line (OSM's ramps meet the
/// carriageway's middle).
pub(super) fn bare_join(
    network: &Network,
    route: &std::collections::VecDeque<Leg>,
    path: &Path,
) -> Option<(f32, f32)> {
    let line = join_line(network, route[0], *route.get(1)?)?;
    let join = path.legs.get(1)?.0;
    // (The path starts where the route's first leg is driven from.)
    Some((join, (line - path.legs[0].1).max(0.0)))
}

/// Where the line is on a slip road's leg `leg` (along its lane, m) that joins the
/// carriageway's leg `next` with no merge lane: the last point of its lane `JOIN_CLEAR` off
/// the through lane's line (OSM's ramps meet the carriageway's middle). Spawns keep
/// behind it.
pub(super) fn join_line(network: &Network, leg: Leg, next: Leg) -> Option<f32> {
    let bare = super::path::slip(network, leg)
        && network.edges[next.edge as usize].carriageway
        && super::path::choices(network, &[leg, next], None)[1] != LaneChoice::Right;
    if !bare {
        return None;
    }
    let (ramp, through) = (network.lane(leg), network.lane(next));
    let (point, u) = (through.point(0.0), through.direction(0.0));
    Some(
        (0..ramp.points.len())
            .rev()
            .find(|&k| left(u).dot(ramp.points[k] - point).abs() >= JOIN_CLEAR)
            .map_or(0.0, |k| ramp.at[k]),
    )
}

/// How far before a join with no merge lane a driver up the ramp starts looking (m), and
/// how much harder than comfortably it'd brake to wait there.
const JOIN_SEE: f32 = 120.0;
/// Its line is where its path is this far off the through lane's (m): a car's width and
/// some room past the lane's half.
const JOIN_CLEAR: f32 = 3.5;
/// It comes into the through lane this far past its line (m).
const JOIN_IN: f32 = 5.0;
/// It looks this far back along the carriageway (m): those it'd come in in front of by the
/// time it's there.
const JOIN_BEHIND: f32 = 300.0;
const JOIN_BRAKING: f32 = 1.5;

/// A driver's step on a carriageway (`along` its path, liking `allowed`): keeps its lane
/// or changes it, and moves on with a change it's making. Merging, where it must wait at
/// the end of the merge lane (from the front axle, m), if it must.
#[allow(clippy::too_many_arguments)]
pub(super) fn lanes(
    network: &Network,
    driver: &mut Driver,
    path: &Path,
    (vehicles, me): (&[Vehicle], usize),
    wheelbase: f32,
    allowed: f32,
    dt: f32,
) -> Option<f32> {
    let along = driver.along;
    let v = driver.speed;
    let mut state = driver.lanes?;
    let (across, _) = path.beside(along);
    let choice = path.choices.first().copied().unwrap_or_default();
    let exit = exit_ahead(network, driver, path).filter(|&d| d < EXIT_REACH);
    // Where the right-hand lane beside its path closes ahead (not an exit lane, which goes
    // on into the slip road: where the lane closes there, past the corner's start).
    let closes = merge_end(path, along)
        .filter(|&end| exit.is_none_or(|exit| end + 2.0 * super::CORNER < exit));
    // In the merge lane, going on in it to where it closes: merging.
    let end = closes.filter(|_| state.lane < 0 && state.change.is_none());
    state.merging = end.is_some();
    if state.merging && v < super::CRAWLING {
        state.waited += dt;
    } else if !state.merging {
        state.waited = 0.0;
    }
    // It waits at the end only once it would have to start braking for it.
    let stop = v * v / (2.0 * driver.temper.braking) + super::REACTION * v + super::DECIDE;
    let done = |driver: &mut Driver, state: Lanes| {
        driver.lanes = Some(state);
        (end.filter(|&end| state.merging && end < stop))
            .map(|end| end - (vehicles[me].half_length - wheelbase / 2.0))
    };
    // Moving over (along the way it drives: `Lanes::advance`).
    if state.change.is_some() {
        return done(driver, state);
    }
    // A lane that ends (fewer lanes on): over to the right, whatever. So too into the exit
    // lane at the last moment.
    // (Not a lane that closes before the exit: a merge lane on the way, which it would
    // have to merge out of again, stopping at its end.)
    let exit_lane = choice == LaneChoice::Right && across.open > OPEN && closes.is_none();
    let late = exit.is_some_and(|d| d < FORCE_EXIT) && exit_lane && state.lane >= 0;
    if state.lane > across.left as i8 || late {
        let to = if late {
            state.lane - 1
        } else {
            across.left as i8
        };
        state.start(to, v, &driver.temper);
        return done(driver, state);
    }
    state.look -= dt;
    let exiting_lane = state.lane < 0 && !state.merging;
    if state.look > 0.0 || exiting_lane {
        return done(driver, state);
    }
    state.look = LOOK;
    let around = Around::of(network, driver, path, (vehicles, me), wheelbase);
    let temper = driver.temper;
    let limit = path.limits[path.at.partition_point(|&a| a <= along).saturating_sub(1)];
    let lane = state.lane;
    // Its acceleration in a lane: behind that lane's leader, and above `V_CRIT` not
    // passing one slower in the lane left of it (from the merge or exit lane it may).
    let gap = |l: i8| around.ahead(l).map(|(_, g, s)| (g, s));
    let own = |l: i8| {
        let mut a = idm(&temper, v, allowed, gap(l));
        if v > V_CRIT
            && l >= 0
            && let Some((_, g, s)) = around.ahead(l + 1)
            && s < v
        {
            a = a.min(idm(&temper, v, allowed, Some((g, s))));
        }
        a
    };
    let now = own(lane);
    // What the followers do: behind it (`behind`, its gap and speed) or behind `ahead`.
    let follow = |(_, g, s): (usize, f32, f32), ahead: Option<(f32, f32)>, me_too: bool| {
        let leader = if me_too {
            Some((g, v))
        } else {
            ahead.map(|(ag, speed)| (g + 2.0 * vehicles[me].half_length + ag, speed))
        };
        idm(&someone(), s, s.max(limit), leader)
    };
    // How hard it lets the new follower brake: waiting at the merge lane's end, more and
    // more (nobody waits for good); near the exit, more too.
    let mut safe = temper.safe * (1.0 + state.waited / MERGE_PATIENCE);
    if exit.is_some_and(|d| d < LATE_EXIT) {
        safe *= 2.0;
    }
    // Courtesy (polite ones): moving left for someone merging ahead or beside, or coming
    // up a ramp to merge, on its right.
    let (point, direction) = path.point(along);
    let merger = (vehicles.iter()).any(|other| {
        let to = other.at - point;
        let (x, side) = (to.dot(direction), left(direction).dot(to));
        other.merging
            && other.realm == vehicles[me].realm
            && x > -vehicles[me].half_length * 2.0
            && x < COURTESY_AHEAD
            && side < 0.0
            && side > -COURTESY_SIDE
            && other.on(path.height(along + x))
    });
    // A car broken down on the shoulder ahead: over to the left for it, and not back
    // right before it's past.
    let broken = super::breakdown::ahead(vehicles, me, (path, along), (point, direction)).is_some();
    // The room a merge has before a short taper closes its lane (see below).
    let room = (end.filter(|_| state.merging && state.waited == 0.0))
        .filter(|&end| short_taper(path, along, end))
        .map(|end| end - MERGE_ROOM);
    let mut best: Option<(f32, i8)> = None;
    for to in [lane + 1, lane - 1] {
        let into_exit = to < 0 && exit.is_some() && exit_lane;
        if to < -1 || (to < 0 && !into_exit) || to > across.left as i8 {
            continue;
        }
        // A lorry never moves left (it keeps right and never passes).
        if to > lane && temper.stays_right {
            continue;
        }
        // Merging or leaving, only to the left or the right.
        if (state.merging && to < lane) || (exit.is_some() && !state.merging && to > lane) {
            continue;
        }
        // Merging where a short taper closes the merge lane (`short_taper`), the change
        // ends `MERGE_ROOM` before it (shorter for it, down to `MERGE_CHANGE`): a lane
        // closing that fast under a change pulled the car across at a jump. Short of room
        // it slows for the lane's end, and the change it needs gets shorter with its
        // speed; standing at the end, it squeezes out whatever.
        if let Some(room) = room
            && room < MERGE_CHANGE * v.max(CHANGE_SPEED)
        {
            continue;
        }
        if broken && to == 0 && lane > 0 && exit.is_none() {
            continue;
        }
        if around.beside[(to + 1) as usize].is_some() {
            continue;
        }
        // The lane goes on far enough.
        let (ahead, _) = path.beside(along + LANE_AHEAD * v.max(10.0));
        if to > ahead.left as i8 {
            continue;
        }
        let leader = around.ahead(to);
        if leader.is_some_and(|(_, g, _)| g < LEAST_GAP) {
            continue;
        }
        let new = own(to);
        // Not into a gap it would have to brake hard in itself.
        if new < -safe {
            continue;
        }
        // The new follower: safe, and (moving left) what it loses; moving right, what the
        // old one gains (Kesting's asymmetric rule: those in the lane to the right don't
        // count on passing).
        let mut others = 0.0;
        if let Some(n) = around.behind(to) {
            let player = !vehicles[n.0].traffic;
            let after = follow(n, None, true);
            let safe = if player { safe.min(1.0) } else { safe };
            if n.1 < LEAST_GAP || after < -safe {
                continue;
            }
            if to > lane {
                others += after - follow(n, gap(to), false);
            }
        }
        if to < lane
            && let Some(o) = around.behind(lane)
        {
            others += follow(o, gap(lane), false) - follow(o, None, true);
        }
        // Keeping right, or having to change: merging, leaving, letting a merger in.
        let mut bias = if to > lane { -temper.keep } else { temper.keep };
        if state.merging || exit.is_some() {
            bias += MUST;
        } else if to > lane && lane == 0 && merger && temper.politeness >= POLITE {
            bias += COURTESY;
        }
        if to > lane && lane == 0 && broken {
            bias += super::breakdown::MOVE_OVER;
        }
        let gain = new - now + temper.politeness * others - temper.threshold + bias;
        if gain > 0.0 && best.is_none_or(|(g, _)| gain > g) {
            best = Some((gain, to));
        }
    }
    if let Some((_, to)) = best {
        state.start(to, v, &temper);
        if let Some(room) = room {
            state.span = state.span.min(room);
        }
        state.merging = false;
    }
    done(driver, state)
}
