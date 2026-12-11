//! Overtaking (user's decisions: every driver goes round something standing or crawling in
//! its lane, a player's car or a wreck, so nothing holds traffic for good; how keen a
//! driver is to pass a slower one and how carefully it checks first come with its
//! temperament, and aggressive ones may misjudge and crash; a pass is a smooth lane change
//! out and back, flooring it while out, user's decision).
//!
//! On a two-way road with a lane each way (not a single-lane one, not one-way), a driver
//! that has followed something slow for its patience (`Temperament::patience`; one
//! standing or crawling: any driver, after `STANDING_PATIENCE`) pulls out into the
//! oncoming lane: an offset left of its path (`Overtake`, on top of the path, which isn't
//! rebuilt), signalling left. It does so only where the road ahead is clear for the
//! distance it needs (no junction, narrow part or end of the road it's on within it),
//! straight enough to see that far and its temperament's margin more
//! (`Temperament::care`: aggressive ones may have less than nothing), and nothing coming
//! the other way would reach it before it's back.
//!
//! The offset moves over along the way it drives, not with time (`Swerve`: a quintic
//! from where it is, level and straight at its end, over a distance growing with its
//! speed), so the car never slides sideways and its body (the rear axle dragged after the
//! front one) points where it goes. Out there it floors it (`Shifter::floored`) up to
//! `PASS_SHARE` of the limit, and settles back to its own speed after (`SETTLE`).
//!
//! One standing or crawling (not held up in a queue: one waiting behind others doesn't
//! pass them all) is passed the same way, into the other lane, where the way is clear for
//! that; where it isn't (a short view, something coming far off), at a walk and only as
//! far out as needed. Behind such a one where it might go round it, a driver stops
//! `ROUND_GAP` back, room to pull out. Out there it keeps its distance to whatever is on
//! the line it's moving along (`drive` follows along the offsets ahead, oncoming cars
//! too), drops back in if something comes the other way before it's alongside, and pulls
//! back in, signalling right, once what it passed is its gap behind it.

use bevy::prelude::*;

use super::network::{Leg, Network};
use super::{CORNERING, CRAWLING, Driver, Path, Vehicle};

/// A driver going round something standing or crawling waits this long first, at most
/// (s), and passes it at a walk at no more than this (m/s), this far beside it (m, past
/// its side).
const STANDING_PATIENCE: f32 = 3.0;
const PASS_SLOW: f32 = 6.0;
const ROOM: f32 = 0.6;
/// ... from this far before it (m).
const SLOW_BEFORE: f32 = 5.0;
/// Behind something standing it might go round, a driver stops this far back (m, bumper
/// to bumper), and looks this far on past that for a junction that rules it out (m).
pub(super) const ROUND_GAP: f32 = 10.0;
const ROUND_JUNCTION: f32 = 40.0;
/// Back in its lane, a driver wants this much room behind it to the one it passed, and
/// this much more for every m/s that one goes (m, s); this much room ahead (m).
const BACK_GAP: f32 = 4.0;
const BACK_TIME: f32 = 0.6;
const ROOM_AHEAD: f32 = 5.0;
/// Moving over (out or back in) takes this long at its speed, but no less than at this
/// speed (s, m/s); dropping back in this long; and no shorter than this (m) even
/// squeezing out past something standing close ahead.
const SWERVE_TIME: f32 = 3.0;
const SWERVE_SPEED: f32 = 5.0;
const DROP_TIME: f32 = 1.5;
const TIGHTEST: f32 = 8.0;
/// Squeezing out from too near behind something standing, the move over goes on at least
/// this fast while it stands (m/s): it turns out on the spot.
const CREEP: f32 = 0.3;
/// Pulling out and back in takes about this long (s) on top of gaining on what it passes.
const PULL_TIME: f32 = SWERVE_TIME;
/// Passing, a driver goes up to this share of the limit (if its own is less), counting on
/// this share of the most its car speeds up flooring it; after, what it goes over its own
/// share eases off by this much a second.
pub(super) const PASS_SHARE: f32 = 1.1;
const COUNT_ON: f32 = 0.8;
pub(super) const SETTLE: f32 = 0.02;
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

/// What a driver may go, its own speed and passing (m/s), and the most its car speeds up
/// flooring it (m/s²).
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    pub own: f32,
    pub passing: f32,
    pub pull: f32,
}

/// A move across, left of the path (m): from where it was (offset, its slope along the
/// way and how that bends, 1/m) to `to`, level and straight there, over `length` of the
/// way (m), `run` of it done. A quintic (minimum jerk from rest): no step in the steering.
#[derive(Clone, Copy, Debug)]
pub(super) struct Swerve {
    from: [f32; 3],
    to: f32,
    length: f32,
    run: f32,
}

impl Swerve {
    fn new(offset: f32) -> Self {
        Self {
            from: [offset, 0.0, 0.0],
            to: offset,
            length: 1.0,
            run: 1.0,
        }
    }

    /// The offset, its slope and its bend `x` further along the way (m).
    fn at(&self, x: f32) -> [f32; 3] {
        let d = self.length;
        let u = (self.run + x) / d;
        if u >= 1.0 {
            return [self.to, 0.0, 0.0];
        }
        let u = u.max(0.0);
        let [p, s, c] = self.from;
        let (v0, a0, to) = (s * d, c * d * d, self.to);
        let (u2, u3, u4, u5) = (u * u, u * u * u, u * u * u * u, u * u * u * u * u);
        let offset = p * (1.0 - 10.0 * u3 + 15.0 * u4 - 6.0 * u5)
            + v0 * (u - 6.0 * u3 + 8.0 * u4 - 3.0 * u5)
            + a0 * (0.5 * u2 - 1.5 * u3 + 1.5 * u4 - 0.5 * u5)
            + to * (10.0 * u3 - 15.0 * u4 + 6.0 * u5);
        let slope = (to - p) * (30.0 * u2 - 60.0 * u3 + 30.0 * u4)
            + v0 * (1.0 - 18.0 * u2 + 32.0 * u3 - 15.0 * u4)
            + a0 * (u - 4.5 * u2 + 6.0 * u3 - 2.5 * u4);
        let bend = (to - p) * (60.0 * u - 180.0 * u2 + 120.0 * u3)
            + v0 * (-36.0 * u + 96.0 * u2 - 60.0 * u3)
            + a0 * (1.0 - 9.0 * u + 18.0 * u2 - 10.0 * u3);
        [offset, slope / d, bend / (d * d)]
    }

    /// Off from where it is now towards `to`, over `length` (m).
    fn aim(&mut self, to: f32, length: f32) {
        *self = Self {
            from: self.at(0.0),
            to,
            length: length.max(0.1),
            run: 0.0,
        };
    }

    /// Whether it's there.
    fn done(&self) -> bool {
        self.run >= self.length
    }
}

/// How far along a quintic move from rest to rest it is `share` of the way over (0 to 1).
fn swerve_share(share: f32) -> f32 {
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let u = (low + high) / 2.0;
        if u * u * u * (10.0 - 15.0 * u + 6.0 * u * u) < share {
            low = u;
        } else {
            high = u;
        }
    }
    high
}

/// How far a driver going `v` moves over (m), out or back in.
fn swerve_length(v: f32) -> f32 {
    SWERVE_TIME * v.max(SWERVE_SPEED)
}

/// A driver passing something: how far left of its path the front axle is (m) and the
/// move across it's making there, where it's heading, how far ahead of its front axle what
/// it passes reaches (m), whether it's going round something standing at a walk, whether
/// it's pulling back in, and for how long it's been out (s).
#[derive(Clone, Copy, Debug)]
pub(super) struct Overtake {
    pub offset: f32,
    swerve: Swerve,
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

    /// How far left of its path it'll be `x` further along it (m), as it moves over now.
    pub fn ahead(&self, x: f32) -> f32 {
        self.swerve.at(x)[0]
    }

    /// On by `distance` along its path (m); standing (`stuck`) squeezing out, the move
    /// over goes on at `CREEP` for `dt`.
    pub fn advance(&mut self, distance: f32, stuck: bool, dt: f32) {
        let creep = if stuck && !self.back { CREEP * dt } else { 0.0 };
        self.swerve.run += distance.max(creep);
        self.offset = self.swerve.at(0.0)[0];
    }

    /// Over towards `target`, over `length` (m).
    fn aim(&mut self, target: f32, length: f32) {
        self.target = target;
        self.swerve.aim(target, length);
    }
}

/// The left of a direction on the map (unit; x east, z south seen from above).
pub(super) fn left(direction: Vec2) -> Vec2 {
    Vec2::new(direction.y, -direction.x)
}

/// What the driver of `vehicles[me]` following `leader` (its index, gap and speed along
/// the lane) on `path` does about passing it, or what it's passing, this step: starting,
/// going on, dropping back, pulling back in (`driver.overtake`), at `pace`. The most it
/// may go while moving over or passing at a walk (m/s).
#[allow(clippy::too_many_arguments)]
pub(super) fn overtaking(
    network: &Network,
    driver: &mut Driver,
    path: &Path,
    vehicles: &[Vehicle],
    me: usize,
    leader: Option<(usize, f32, f32)>,
    pace: Pace,
    dt: f32,
) -> Option<f32> {
    driver.rest = (driver.rest - dt).max(0.0);
    let mine = &vehicles[me];
    let v = driver.speed;
    let along = driver.along;
    let (point, direction) = path.point(along);
    let length = 2.0 * mine.half_length;
    let Some(mut o) = driver.overtake else {
        start(network, driver, path, vehicles, me, leader, pace, dt);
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
            o.aim(0.0, swerve_length(v));
        } else if ahead_of_it
            && (o.time > LONGEST
                || coming(
                    network,
                    driver,
                    path,
                    vehicles,
                    me,
                    (still, slowest),
                    (o.target, o.slow),
                    pace,
                    0.0,
                ))
        {
            // Something coming before it's alongside: drop back.
            o.back = true;
            o.aim(0.0, DROP_TIME * v.max(SWERVE_SPEED));
        }
    }
    if o.back && o.swerve.done() {
        driver.overtake = None;
        driver.rest = REST;
        return None;
    }
    driver.overtake = Some(o);
    // Moving over no faster than it takes a bend as sharp as the sharpest of the move
    // left (pulling out from standing close behind something: slowly).
    let temper = driver.temper;
    let rest = (o.swerve.length - o.swerve.run).max(0.0);
    let bend = (0..=8)
        .map(|k| o.swerve.at(rest * k as f32 / 8.0)[2].abs())
        .fold(0.0, f32::max);
    let swerving = temper.bend((CORNERING / bend.max(1e-6)).sqrt());
    // Going round something standing at a walk: at a walk beside it, slowing for that
    // before.
    let before = (o.reach - 2.0 * mine.half_length - 2.0 * SLOW_BEFORE).max(0.0);
    let walk = if o.slow {
        (PASS_SLOW * PASS_SLOW + 2.0 * temper.braking * before).sqrt()
    } else {
        f32::INFINITY
    };
    Some(walk.min(swerving))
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
    pace: Pace,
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
    let slow = standing || speed < pace.own * (1.0 - temper.slower);
    let room = if standing { ROUND_GAP } else { 0.0 };
    let close = gap < temper.wanted_gap(v, speed) * 1.5 + 10.0 + room;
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
    // How far out: into the other lane; past what's standing, at least as far as needed.
    let apart = super::network::lanes_apart(network, leg, s);
    if apart < 2.0 {
        return;
    }
    let (point, direction) = path.point(driver.along);
    let reach = other.half_length * other.forward.perp_dot(direction).abs()
        + other.half_width * other.forward.dot(direction).abs();
    let need = left(direction).dot(other.at - point) + reach + mine.half_width + ROOM;
    let still =
        gap + 2.0 * other.half_length + 2.0 * mine.half_length + BACK_GAP + BACK_TIME * speed;
    let clear = |target: f32, slow: bool| {
        !coming(
            network,
            driver,
            path,
            vehicles,
            me,
            (still, speed),
            (target, slow),
            pace,
            temper.care,
        )
    };
    // Into the other lane, flooring it, where it can; something standing also at a walk
    // only as far out as needed, where it can see and has time for that.
    let brisk = pace.passing >= speed + 1.0 && (!standing || need <= apart);
    let (target, slow) = if brisk && clear(apart, false) {
        (apart, false)
    } else if standing && clear(need.clamp(0.5, apart.max(0.5)), true) {
        (need.clamp(0.5, apart.max(0.5)), true)
    } else {
        return;
    };
    // Moving over at the pace it'll have halfway (flooring it, not at a walk), or round
    // something standing so as to be out far enough before it.
    let pace_then = if slow {
        v
    } else {
        (v + 0.5 * SWERVE_TIME * COUNT_ON * pace.pull).min(pace.passing.max(v))
    };
    let mut length = swerve_length(pace_then);
    if standing {
        let fit = gap / swerve_share((need / target).clamp(0.0, 1.0)).max(0.1);
        length = length.min(fit).max(TIGHTEST);
    }
    driver.behind = 0.0;
    let mut overtake = Overtake {
        offset: 0.0,
        swerve: Swerve::new(0.0),
        target,
        reach: gap + 2.0 * other.half_length + mine.half_length + 2.0,
        slow,
        back: false,
        time: 0.0,
    };
    overtake.aim(target, length);
    driver.overtake = Some(overtake);
}

/// How long gaining `still` (m) takes going `faster` (m/s) than what it gains on,
/// speeding up at `pull` (m/s²) until `most` faster (s).
fn time_to_gain(still: f32, faster: f32, pull: f32, most: f32) -> f32 {
    let most = most.max(faster).max(1.0);
    let pull = pull.max(0.1);
    let faster = faster.max(0.0);
    let t = (most - faster) / pull;
    let gained = faster * t + 0.5 * pull * t * t;
    if still <= gained {
        ((faster * faster + 2.0 * pull * still).sqrt() - faster) / pull
    } else {
        t + (still - gained) / most
    }
}

/// Whether passing what's ahead of a driver (gaining `still` on it, going `speed`, out
/// `target` left of its path, at a walk if `slow`, at `pace`) is out of the question: the road for the distance it needs isn't a
/// two-way road with a lane each way without a junction or narrow part, or can't be seen
/// for that and `care` (s) more, or something is in the way out there or coming the other
/// way that would get there before it's back in, with `care` to spare.
#[allow(clippy::too_many_arguments)]
fn coming(
    network: &Network,
    driver: &Driver,
    path: &Path,
    vehicles: &[Vehicle],
    me: usize,
    (still, speed): (f32, f32),
    (target, slow): (f32, bool),
    pace: Pace,
    care: f32,
) -> bool {
    let mine = &vehicles[me];
    let v = driver.speed;
    let along = driver.along;
    let first = path.at.partition_point(|&a| a <= along);
    let limit = path.limits[first.saturating_sub(1)];
    // How long it's out and how far it goes meanwhile: flooring it (at a walk, as it
    // speeds up anyway) up to what it may go passing.
    let (pass, pull) = if slow {
        (PASS_SLOW.min(pace.passing), driver.temper.acceleration)
    } else {
        (pace.passing.max(v), COUNT_ON * pace.pull)
    };
    let pass = pass.max(speed + 1.0);
    let gain = time_to_gain(still, v - speed, pull, pass - speed);
    let time = gain + PULL_TIME;
    let needed = if slow {
        still + 10.0
    } else {
        still + speed * gain + pass * PULL_TIME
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

/// Whether a driver might go round something standing `gap` ahead (m) where it is: on a
/// two-way road with a lane each way, no narrow part or junction near.
pub(super) fn may_go_round(network: &Network, driver: &Driver, gap: f32) -> bool {
    let along = driver.along;
    two_way(network, driver.route[0])
        && driver.narrow.is_none()
        && !(driver.crossings.iter())
            .any(|c| c.entry - along < gap + ROUND_JUNCTION && c.entry - along > -JUNCTION_BEHIND)
}
