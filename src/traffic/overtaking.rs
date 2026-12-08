//! Overtaking (user's decisions: every driver goes round something standing or crawling in
//! its lane, a player's car or a wreck, so nothing holds traffic for good; how keen a
//! driver is to pass a slower one and how carefully it checks first come with its
//! temperament, and aggressive ones may misjudge and crash).
//!
//! On a two-way road with a lane each way (not a single-lane one, not one-way), a driver
//! that has followed something slow for its patience (`Temperament::patience`; one
//! standing or crawling: any driver, after `STANDING_PATIENCE`) pulls out into the
//! oncoming lane: an offset left of its path (`Overtake`, eased over as it moves into a turn
//! lane, on top of the path, which isn't rebuilt), signalling left. It does so only where
//! the road ahead is clear for the distance it needs (no junction, narrow part or end of
//! the road it's on within it), straight enough to see that far and its temperament's
//! margin more (`Temperament::care`: aggressive ones may have less than nothing), and
//! nothing coming the other way would reach it before it's back. One standing or
//! crawling (not held up in a queue: one waiting behind others doesn't pass them all) is
//! passed at a walk, the offset only as far as needed. Out there it keeps its distance to
//! whatever is on its way there (`drive` follows along the offset line, oncoming cars
//! too), drops back in if something comes the other way before it's alongside, and pulls
//! back in, signalling right, once what it passed is its gap behind it.

use bevy::prelude::*;

use super::network::{Leg, Network};
use super::{CRAWLING, Driver, Path, Vehicle};

/// A driver going round something standing or crawling waits this long first, at most
/// (s), and passes it at no more than this (m/s), this far beside it (m, past its side).
const STANDING_PATIENCE: f32 = 3.0;
const PASS_SLOW: f32 = 6.0;
const ROOM: f32 = 0.6;
/// ... from this far before it (m).
const SLOW_BEFORE: f32 = 5.0;
/// Back in its lane, a driver wants this much room behind it to the one it passed, and
/// this much more for every m/s that one goes (m, s); this much room ahead (m).
const BACK_GAP: f32 = 4.0;
const BACK_TIME: f32 = 0.6;
const ROOM_AHEAD: f32 = 5.0;
/// Pulling out and back in takes about this long (s), and the offset moves at most this
/// share of the speed sideways, but at least this fast (m/s).
const PULL_TIME: f32 = 2.0;
const SIDEWAYS: f32 = 0.15;
const LEAST_SIDEWAYS: f32 = 0.4;
/// The view along the road ends where its path strays this far from straight ahead (m).
const SIGHT_WIDTH: f32 = 6.0;
/// Drivers see cars coming beyond their path this far ahead, this near straight ahead
/// (m), coming faster than the limit by this share.
const SEE_FAR: f32 = 400.0;
const SEE_WIDE: f32 = 8.0;
const SPEEDING: f32 = 1.1;
/// A driver that decided not to pass looks again after this long, and one that passed or
/// dropped back waits this long before passing again (s); none is out longer than this.
const LOOK_AGAIN: f32 = 0.5;
const REST: f32 = 5.0;
const LONGEST: f32 = 30.0;
/// Something in the way this near the oncoming lane's line counts (m); this near its own
/// lane's (and not coming), it's what it passes.
const IN_THE_WAY: f32 = 2.5;
const OWN_LANE: f32 = 1.2;
/// No passing in a junction it's in, up to this far past where its leg in ended (m).
const JUNCTION_BEHIND: f32 = 20.0;

/// A driver passing something: how far left of its path the front axle is (m), where it's
/// heading, how far ahead of its front axle what it passes reaches (m), whether it's going
/// round something standing at a walk, whether it's pulling back in, and for how long it's
/// been out (s).
#[derive(Clone, Copy, Debug)]
pub(super) struct Overtake {
    pub offset: f32,
    pub target: f32,
    pub reach: f32,
    pub slow: bool,
    pub back: bool,
    pub time: f32,
}

impl Overtake {
    /// The indicators it shows: left pulling out, right pulling back in.
    pub fn indicators(&self) -> Option<[bool; 2]> {
        if self.back {
            Some([false, true])
        } else if self.target - self.offset > 0.2 {
            Some([true, false])
        } else {
            None
        }
    }
}

/// The left of a direction on the map (unit; x east, z south seen from above).
pub(super) fn left(direction: Vec2) -> Vec2 {
    Vec2::new(direction.y, -direction.x)
}

/// What the driver of `vehicles[me]` following `leader` (its index, gap and speed along
/// the lane) on `path` (its front axle `along` it, at the path's point `first`) does
/// about passing it, or what it's passing, this step: starting, going on, dropping back,
/// pulling back in (`driver.overtake`). The most it may go while passing (m/s), if less
/// than `allowed` (what it would like to go).
#[allow(clippy::too_many_arguments)]
pub(super) fn overtaking(
    network: &Network,
    driver: &mut Driver,
    path: &Path,
    vehicles: &[Vehicle],
    me: usize,
    leader: Option<(usize, f32, f32)>,
    allowed: f32,
    dt: f32,
) -> Option<f32> {
    driver.rest = (driver.rest - dt).max(0.0);
    let mine = &vehicles[me];
    let v = driver.speed;
    let along = driver.along;
    let (point, direction) = path.point(along);
    let length = 2.0 * mine.half_length;
    let Some(mut o) = driver.overtake else {
        start(network, driver, path, vehicles, me, leader, allowed, dt);
        return None;
    };
    o.time += dt;
    // What's in its lane beside it or ahead as far as what it passes reached, to pass
    // still (the most it must still gain on them, m; whether any is still all ahead of it;
    // how far ahead they reach now).
    let (mut still, mut ahead_of_it, mut slowest) = (f32::NEG_INFINITY, false, f32::INFINITY);
    let mut reach = f32::NEG_INFINITY;
    for (j, other) in vehicles.iter().enumerate() {
        if j == me || other.realm != mine.realm || other.at.distance(point) > 80.0 {
            continue;
        }
        let to = other.at - point;
        let (x, side) = (to.dot(direction), left(direction).dot(to));
        // In its lane, not coming the other way.
        if side.abs() > 1.5 || other.velocity.dot(direction) < -1.0 {
            continue;
        }
        let half = other.half_length;
        let gap = BACK_GAP + BACK_TIME * other.velocity.length();
        if x + half >= -length - gap && x - half <= o.reach.max(ROOM_AHEAD + 0.5 * v) {
            still = still.max(x + half + length + gap);
            reach = reach.max(x + half + 2.0);
            ahead_of_it |= x - half > 0.0;
            slowest = slowest.min(other.velocity.dot(direction).max(0.0));
        }
    }
    o.reach = reach;
    if !o.back {
        let out = o.offset > 0.8 * o.target;
        if still == f32::NEG_INFINITY && out {
            // Past it: back in.
            o.back = true;
        } else if ahead_of_it
            && (o.time > LONGEST
                || coming(
                    network, driver, path, vehicles, me, still, slowest, o.target, 0.0,
                ))
        {
            // Something coming before it's alongside: drop back.
            o.back = true;
        }
        if o.back {
            o.target = 0.0;
        }
    }
    let sideways = (SIDEWAYS * v).max(LEAST_SIDEWAYS) * dt;
    o.offset += (o.target - o.offset).clamp(-sideways, sideways);
    if o.back && o.offset <= 1e-3 {
        driver.overtake = None;
        driver.rest = REST;
        return None;
    }
    driver.overtake = Some(o);
    // Going round something standing: at a walk beside it, slowing for that before.
    let before = (o.reach - 2.0 * mine.half_length - 2.0 * SLOW_BEFORE).max(0.0);
    let braking = driver.temper.braking;
    o.slow
        .then(|| (PASS_SLOW * PASS_SLOW + 2.0 * braking * before).sqrt())
}

/// Whether a driver following `leader` starts passing it (`overtaking`).
#[allow(clippy::too_many_arguments)]
fn start(
    network: &Network,
    driver: &mut Driver,
    path: &Path,
    vehicles: &[Vehicle],
    me: usize,
    leader: Option<(usize, f32, f32)>,
    allowed: f32,
    dt: f32,
) {
    let temper = driver.temper;
    let v = driver.speed;
    let Some((j, gap, speed)) = leader else {
        driver.behind = 0.0;
        return;
    };
    let other = &vehicles[j];
    let standing = speed < CRAWLING;
    let slow = standing || speed < allowed * (1.0 - temper.slower);
    let close = gap < temper.wanted_gap(v, speed) * 1.5 + 10.0;
    // Not one held up behind others, nor one passing.
    if !slow || !close || other.queued || other.passing {
        driver.behind = 0.0;
        return;
    }
    driver.behind += dt;
    let patience = if standing {
        temper.patience.min(STANDING_PATIENCE)
    } else {
        temper.patience
    };
    if driver.behind < patience || driver.rest > 0.0 {
        return;
    }
    driver.rest = LOOK_AGAIN;
    let mine = &vehicles[me];
    let leg = driver.route[0];
    let s = driver.start + driver.along;
    // How far out: into the other lane, or past what's standing as far as needed.
    let apart = super::network::lanes_apart(network, leg, s);
    let (point, direction) = path.point(driver.along);
    let reach = other.half_length * other.forward.perp_dot(direction).abs()
        + other.half_width * other.forward.dot(direction).abs();
    let target = if standing {
        let side = left(direction).dot(other.at - point);
        (side + reach + mine.half_width + ROOM).clamp(0.5, apart.max(0.5))
    } else {
        apart
    };
    if apart < 2.0 {
        return;
    }
    // How long and how far it takes.
    let pass = if standing {
        PASS_SLOW.min(allowed)
    } else {
        allowed
    };
    if pass < speed + 1.0 {
        return;
    }
    let still =
        gap + 2.0 * other.half_length + 2.0 * mine.half_length + BACK_GAP + BACK_TIME * speed;
    if coming(
        network,
        driver,
        path,
        vehicles,
        me,
        still,
        speed,
        target,
        temper.care,
    ) {
        return;
    }
    driver.behind = 0.0;
    driver.overtake = Some(Overtake {
        offset: 0.0,
        target,
        reach: gap + 2.0 * other.half_length + (mine.half_length + mine.half_length) / 2.0 + 2.0,
        slow: standing,
        back: false,
        time: 0.0,
    });
}

/// Whether passing what's ahead of a driver (gaining `still` on it, going `speed`, out
/// `target` left of its path) is out of the question: the road for the distance it needs
/// isn't a two-way road with a lane each way without a junction or narrow part, or can't be
/// seen for that and `care` (s) more, or something is in the way out there or coming the
/// other way that would get there before it's back in, with `care` to spare.
#[allow(clippy::too_many_arguments)]
fn coming(
    network: &Network,
    driver: &Driver,
    path: &Path,
    vehicles: &[Vehicle],
    me: usize,
    still: f32,
    speed: f32,
    target: f32,
    care: f32,
) -> bool {
    let mine = &vehicles[me];
    let v = driver.speed;
    let along = driver.along;
    let first = path.at.partition_point(|&a| a <= along);
    let limit = path.limits[first.saturating_sub(1)];
    let pass = (driver.temper.speed * limit).max(v).max(speed + 1.0);
    let time = still / (pass - speed).max(1.0) + PULL_TIME;
    let needed = if speed < CRAWLING {
        still + 10.0
    } else {
        pass * time
    };
    // The road it's on and goes on along.
    let mut left_to_check = needed + 10.0;
    for (i, &leg) in driver.route.iter().enumerate() {
        if !two_way(network, leg) {
            return true;
        }
        let from = if i == 0 { driver.start + along } else { 0.0 };
        left_to_check -= network.lane(leg).length() - from;
        if left_to_check <= 0.0 {
            break;
        }
    }
    if left_to_check > 0.0 {
        return true;
    }
    if driver.narrow.is_some()
        || (driver.crossings.iter())
            .any(|c| c.entry - along < needed + 10.0 && c.entry - along > -JUNCTION_BEHIND)
    {
        return true;
    }
    // The view ahead.
    let (front, heading) = path.point(along);
    let mut sight = path.length() - along;
    for k in first..path.points.len() {
        if heading.perp_dot(path.points[k] - front).abs() > SIGHT_WIDTH {
            sight = path.at[k] - along;
            break;
        }
    }
    let speeding = SPEEDING * limit;
    if sight < needed + (care * speeding).max(0.0) {
        return true;
    }
    // Anything out there in the way, or coming: along its path, and beyond it straight
    // ahead where the path goes on straight to its end.
    let straight = sight >= path.length() - along - 1.0;
    for (j, other) in vehicles.iter().enumerate() {
        if j == me || other.realm != mine.realm {
            continue;
        }
        let to = other.at - front;
        let x = to.dot(heading);
        if x < 0.0 || x > SEE_FAR || (x > sight && !straight) {
            continue;
        }
        let towards = -other.velocity.dot(heading);
        let (p, d) = path.point(along + x);
        let side = left(d).dot(other.at - p);
        // What's in its own lane, not coming, is what it passes.
        if side.abs() < OWN_LANE && towards <= 1.0 {
            continue;
        }
        let wide = if x > sight { SEE_WIDE } else { IN_THE_WAY };
        if (side - target).abs() > wide {
            continue;
        }
        if towards > 1.0 {
            // Coming: it must not get there before it's back, with its care to spare.
            if x < needed + towards * (time + care).max(0.0) {
                return true;
            }
        } else if x < needed + 10.0 {
            // Standing or going its way out there.
            return true;
        }
    }
    false
}

/// Whether a leg is on a two-way road with a lane each way (not one-way, not single-lane).
fn two_way(network: &Network, leg: Leg) -> bool {
    let edge = &network.edges[leg.edge as usize];
    edge.oneway == 0 && !edge.single
}
