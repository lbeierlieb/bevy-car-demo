//! What one that flees does with a chaser right behind it, beside it or coming at it: the look ahead of `attack`, turned round.
//!
//! What it can do is a fixed number of things (`CAN`): on along its way, to either side, braking, each now or a little
//! later, or first to the one side and then to the other. Each is played forward (`LOOK` steps of `DT`, with what its car can at its
//! speed on the ground there) against each thing the chaser may do (`MAY`): after it by what it has done, as quick as an AI
//! car sees it or as slow as a person does, or on the way it goes, committed. Nobody knows what the chaser means to do, only where
//! it is and what a car like it can. The best is the one that leaves it untouched whatever the chaser does, and the chaser the
//! farther off, or going the wrong way too fast, in the end (`Played::costs`).
//!
//! It looks again every `THINK` steps, so what's best done later is put off until it's best done now: a chaser that's
//! let come near is committed, one that sees it early comes along. What's begun is done to its end (`KEPT`), or it'd dither
//! in front of the chaser, unless something's in the way by then. Only where something is clearly better than just
//! driving on (`BETTER`) does it leave what its `Driver` says; with nobody near it looks at nothing.
//!
//! Of things nearly as good (`NEARLY`) the round's chance takes one, another each time somebody comes near.

use bevy::prelude::*;

use super::attack::{
    Able, Body, DT, EVERY, GAP, HARD, LOOK, MINDS, MOST, NEAR, Road, SOON, STANDS_ABOUT, Ways, gap,
    pursues, steers_by,
};
use super::chase::{OFF_ROAD, Player, Seen};
use super::manoeuvre::{Pose, Standing};
use super::net::Net;
use super::roam::{Desk, Not, Work};
use super::{Other, STEP};
use crate::car::{Car, DriverInput};
use crate::maths;
use crate::net::protocol::PlayerId;
use crate::road_graph::Leg;

/// It looks so often (steps), taken up so many after.
const THINK: u64 = 12;
const TAKES: u64 = 6;
/// So many chasers are looked at each by itself, the soonest there; the others drive on as they do.
const CHASERS: usize = 2;
/// One straight behind it counts only so much faster than it (m/s): then it may shoot past.
const FASTER: f32 = 6.0;
/// Slower than this (m/s) it's another matter (`Player::break_out`).
const SLOW: f32 = 5.0;

/// One way for so many steps before the other way.
const FEINTS: usize = 3;
/// To a side for so many steps, as far as there's room.
const FOR: [usize; 3] = [6, 4, 2];
/// What it can do: to which side (1 left) from which step on, and from which step on it brakes for how many.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Does {
    side: f32,
    from: usize,
    /// Only for a moment, and then to the other side.
    feint: bool,
    brakes: Option<(usize, usize)>,
}

const fn does(side: f32, from: usize, brakes: Option<(usize, usize)>) -> Does {
    Does {
        side,
        from,
        feint: false,
        brakes,
    }
}

const fn feint(side: f32, from: usize) -> Does {
    Does {
        side,
        from,
        feint: true,
        brakes: None,
    }
}

const CAN: [Does; 18] = [
    does(0.0, 0, None),
    does(1.0, 0, None),
    does(-1.0, 0, None),
    does(1.0, 3, None),
    does(-1.0, 3, None),
    feint(1.0, 0),
    feint(-1.0, 0),
    feint(1.0, 3),
    feint(-1.0, 3),
    does(0.0, 0, Some((0, LOOK))),
    does(0.0, 0, Some((0, 7))),
    does(0.0, 0, Some((5, LOOK))),
    does(1.0, 0, Some((0, LOOK))),
    does(-1.0, 0, Some((0, LOOK))),
    does(1.0, 0, Some((4, LOOK))),
    does(-1.0, 0, Some((4, LOOK))),
    does(1.0, 4, Some((2, LOOK))),
    does(-1.0, 4, Some((2, LOOK))),
];

/// What a chaser may do: after it as it was so many steps ago, or on as it goes; how likely each is.
const MAY: [(Option<usize>, f32); 3] = [(Some(1), 0.1), (Some(3), 0.65), (None, 0.25)];

/// So much of what it costs is the worst the chaser can do.
const WORST: f32 = 0.1;
/// A touch costs 1, so much less for each second until it; running into something as fast as `HARD` so much.
const LATER: f32 = 0.15;
const CRASHES: f32 = 1.2;
/// Untouched, being passed by nearer than so much (m) costs up to this; and up to so much with the chaser there again at once, as
/// little as nothing with it so far off (s).
const CLOSE: f32 = 0.8;
const SCRAPES: f32 = 0.2;
const AGAIN: f32 = 0.5;
const FAR_OFF: f32 = 6.0;
/// A chaser is that far off: as long as it takes to be there at such a speed (m/s), and to turn round if it goes the other
/// way (s, and so much more for each m/s).
const COMES: f32 = 18.0;
const ROUND: (f32, f32) = (2.0, 0.15);
/// Each m/s it's slower in the end than now costs so much, and each metre over open ground.
const SLOWER: f32 = 0.012;
const OPEN: f32 = 0.01;
/// It leaves its way only for what's so much better, and what it's at only for what's so much better than that (or for its
/// way, once that's better).
const BETTER: f32 = 0.12;
const KEPT: f32 = 0.5;
/// The round's chance makes up to so much of a difference.
const NEARLY: f32 = 0.05;

/// What it's to do now: the bend it steers for (1/m) and its pedals (1 flat out, -1 braking).
#[derive(Clone, Copy, Debug)]
struct Choice {
    which: usize,
    /// Begun at that step.
    since: u64,
    bend: f32,
    pull: f32,
}

/// One way it can go: where it is at each step.
struct Played {
    bodies: [Body; LOOK + 1],
    /// Ran into something by then, so fast (m/s).
    crashed: Option<(usize, f32)>,
    /// Over open ground (m).
    open: f32,
    /// What it does at once.
    first: (f32, f32),
}

/// What it looks at.
struct Look {
    me: (Body, Able, f32),
    /// Where it's on its way, and that way on.
    on: Option<(Leg, f32)>,
    legs: Vec<Leg>,
    /// The chasers, how each turns.
    them: Vec<(Body, Able)>,
    others: Vec<Other>,
    was: Option<Choice>,
    /// The step it's taken up at.
    step: u64,
    seed: u64,
}

/// How fast it can be at each of the points of `road` for the bends there (m/s).
fn paces(road: &Road, able: &Able) -> Vec<f32> {
    let points = &road.points;
    let mut most = vec![f32::INFINITY; points.len()];
    for i in 1..points.len() - 1 {
        let (a, b) = (points[i] - points[i - 1], points[i + 1] - points[i]);
        let turn = maths::atan2(a.perp_dot(b).abs(), a.dot(b));
        let bend = turn / (0.5 * (a.length() + b.length())).max(0.5);
        // (A line cuts the corners a road's middle has.)
        most[i] = (able.lateral / (0.6 * bend).clamp(1e-4, able.tightest)).sqrt();
    }
    for i in (0..points.len() - 1).rev() {
        let brakes = 2.0 * 0.8 * able.braking * GAP;
        most[i] = most[i].min((most[i + 1] * most[i + 1] + brakes).sqrt());
    }
    most
}

impl Look {
    /// What's best to do; none: what its driver says.
    fn choose(&self, net: &Net) -> Option<Choice> {
        let (mut me, able, height) = self.me;
        let late = TAKES as f32 * STEP;
        let was = self.was;
        let (bend, pull) = was.map_or((me.bend, 0.0), |was| (was.bend, was.pull * able.braking));
        me.step(&able, 1.0, bend, pull, late);
        let them: Vec<(Body, Able)> = (self.them.iter())
            .map(|&(mut him, able)| {
                him.step(&able, 1.0, him.bend, 0.0, late);
                (him, able)
            })
            .collect();
        let reach = me.speed * LOOK as f32 * DT + 12.0;
        let ways = Ways {
            net,
            standing: Standing::about(
                net,
                me.at + me.forward * reach / 2.0,
                reach.min(STANDS_ABOUT),
                3.0,
            ),
            others: &self.others,
        };
        let road = match self.on {
            Some((leg, s)) => {
                let length = net.graph.stretches[leg.stretch as usize].length();
                let s = if leg.forward { s } else { length - s } + me.speed * late;
                Road::along(net, &me, (leg, s), |leg| {
                    let at = self.legs.iter().position(|on| *on == leg);
                    at.and_then(|at| self.legs.get(at + 1).copied())
                        .or_else(|| net.straight_on(leg))
                })
            }
            None => Road::of(net, &me, height)?,
        };
        let paces = paces(&road, &able);
        // (What it's at goes on from where it is.)
        let done = |k: usize| match was {
            Some(was) if was.which == k => {
                ((self.step - was.since) as f32 * STEP / DT).round() as usize
            }
            _ => 0,
        };
        let costs: Vec<(f32, Played)> = (CAN.iter().enumerate())
            .map(|(k, does)| {
                let played = play(
                    &ways,
                    (&able, &road, &paces),
                    (me, height),
                    (*does, done(k)),
                );
                (played.costs(&able, &them, me.speed), played)
            })
            .collect();
        let on = costs[0].0;
        let liked = |k: usize| {
            let kept = was.is_some_and(|was| was.which == k);
            costs[k].0 + NEARLY * super::luck(self.seed, k as u64) - if kept { KEPT } else { 0.0 }
        };
        let best = (1..CAN.len()).min_by(|&a, &b| liked(a).total_cmp(&liked(b)))?;
        let better = match was {
            Some(was) if was.which == best => 0.0,
            Some(_) => BETTER / 2.0,
            None => BETTER,
        };
        let (cost, played) = &costs[best];
        if *cost > on - better {
            return None;
        }
        // (Put off: on until then.)
        let does = CAN[best];
        let done = done(best);
        let later = (does.side == 0.0 || does.from > done)
            && does.brakes.is_none_or(|(from, _)| from > done);
        let swerved = does.from + FOR[0] + if does.feint { FEINTS + 2 } else { 0 };
        let over = done >= does.brakes.map_or(swerved, |(from, count)| from + count);
        let (bend, pull) = played.first;
        (!later && !over).then_some(Choice {
            which: best,
            since: self.step - (done as f32 * DT / STEP) as u64,
            bend,
            pull,
        })
    }
}

/// How it goes if it does that.
fn play(
    ways: &Ways,
    (able, road, paces): (&Able, &Road, &[f32]),
    (me, height): (Body, f32),
    (does, done): (Does, usize),
) -> Played {
    let once = |count: usize| {
        let mut played = Played {
            bodies: [me; LOOK + 1],
            crashed: None,
            open: 0.0,
            first: (0.0, 0.0),
        };
        let (mut now, mut s, mut hold, mut high) = (me, 0.0, 1.0, height);
        let mut offset = road.offset;
        for i in 0..LOOK {
            let step = i + done;
            let on = step.wrapping_sub(does.from);
            let (side, swerves) = match does.feint {
                _ if does.side == 0.0 || step < does.from => (0.0, false),
                false => (does.side, on < count),
                true if on < FEINTS => (does.side, true),
                true => (-does.side, on < FEINTS + count + 2),
            };
            let bend = if swerves {
                side * able.bends(now.speed, hold)
            } else {
                road.bend(&now, s, offset)
            };
            let brakes = does
                .brakes
                .is_some_and(|(from, count)| (from..from + count).contains(&step));
            let most = paces[((s / GAP) as usize).min(paces.len() - 1)];
            let pull = if brakes || now.speed > most + 0.5 {
                -able.braking
            } else {
                able.accel
            };
            if i == 0 {
                played.first = (bend, pull.signum());
            }
            now.step(able, hold, bend, pull, DT);
            s += now.speed * DT;
            if swerves {
                offset = road.beside(now.at, s);
            }
            played.bodies[i + 1] = now;
            if i % EVERY == 1 && played.crashed.is_none() {
                let time = (i + 1) as f32 * DT;
                if let Some(hard) = ways.others(&now, able.half, time) {
                    played.crashed = Some((i, hard));
                    continue;
                }
                let metres = now.speed * DT * EVERY as f32;
                match ways.ground(&now, able.half, high, metres) {
                    Some((holds, height, open)) => {
                        (hold, high) = (holds, height);
                        played.open += if open { metres } else { 0.0 };
                        if played.open > OFF_ROAD {
                            played.crashed = Some((i, now.speed));
                        }
                    }
                    None => played.crashed = Some((i, now.speed)),
                }
            }
        }
        played
    };
    if does.side == 0.0 {
        let mut played = once(0);
        // (Its driver knows its way better than this does.)
        if does.brakes.is_none() && ways.others.is_empty() {
            (played.crashed, played.open) = (None, 0.0);
        }
        return played;
    }
    let mut last = None;
    for count in FOR {
        let played = once(count);
        if played.crashed.is_none() {
            return played;
        }
        last = Some(played);
    }
    last.unwrap()
}

impl Played {
    /// What it costs with them after it, going `speed` (m/s) as it began.
    fn costs(&self, able: &Able, them: &[(Body, Able)], speed: f32) -> f32 {
        let end = &self.bodies[LOOK];
        let own = SLOWER * (speed - end.speed).max(0.0) + OPEN * self.open;
        let crash = self
            .crashed
            .map_or(0.0, |(_, hard)| CRASHES * (hard / HARD).clamp(0.3, 1.0));
        let worst = (them.iter())
            .map(|(him, theirs)| {
                let (mut cost, mut worst) = (0.0, 0.0f32);
                for (sees, likely) in MAY {
                    let costs = self.against(able, (*him, theirs), sees);
                    cost += likely * costs;
                    worst = worst.max(costs);
                }
                (cost + WORST * worst) / (1.0 + WORST)
            })
            .fold(0.0, f32::max);
        worst.max(crash) + 0.3 * worst.min(crash) + own
    }

    /// What it costs with this one after it, that sees what it did so many steps ago.
    fn against(&self, able: &Able, (him, theirs): (Body, &Able), sees: Option<usize>) -> f32 {
        let mut now = him;
        let (mut least, mut missed) = (f32::INFINITY, false);
        for i in 0..LOOK {
            let me = &self.bodies[i + 1];
            let (bend, pull) = match sees {
                None => (him.bend * (1.0 - i as f32 / 10.0).max(0.0), 0.0),
                Some(_) if missed => (0.0, -theirs.braking),
                Some(late) => {
                    // (Where it'd be by now had it gone on as it did then.)
                    let mut saw = self.bodies[i.saturating_sub(late)];
                    saw.at += saw.velocity() * DT * late.min(i) as f32;
                    pursues(&now, theirs, &saw)
                }
            };
            now.step(theirs, 1.0, bend, pull, DT);
            let apart = gap(&now, theirs.half, (me.at, me.forward), able.half);
            if apart < 0.0 {
                return 1.0 - LATER * (i + 1) as f32 * DT;
            }
            missed |= apart > least + 1.5 && (me.at - now.at).dot(now.forward) < 0.0;
            least = least.min(apart);
        }
        let end = &self.bodies[LOOK];
        let to = end.at - now.at;
        let away = (1.0 - now.forward.dot(to.normalize_or(now.forward))) / 2.0;
        let closing = (now.velocity() - end.velocity()).dot(to.normalize_or_zero());
        let off = (to.length() - 4.5).max(0.0) / (COMES / 3.0 + closing.max(0.0))
            + away * (ROUND.0 + ROUND.1 * now.speed);
        SCRAPES * (1.0 - least / CLOSE).max(0.0) + AGAIN * (1.0 - off / FAR_OFF).max(0.0)
    }
}

/// Its look ahead as it goes on.
#[derive(Default)]
pub(super) struct Dodge {
    /// How the chasers moved as it last looked (m/s).
    seen: Vec<(PlayerId, Vec2)>,
    asked: Option<(u64, Work<Option<Choice>>)>,
    choice: Option<Choice>,
    /// How often one has come near it, and until when that's the same one (steps).
    times: u64,
    near: u64,
}

impl Dodge {
    /// Whether it does something else than its driver says.
    #[cfg(test)]
    pub fn at_it(&self) -> Option<usize> {
        self.choice.map(|choice| choice.which)
    }
}

impl Player {
    /// With one of `them` near, each able to that much: `input` keeps out of its way, once that's better than driving on.
    pub(super) fn dodges(
        &mut self,
        car: &Car,
        them: &[(Seen, Able)],
        seed: u64,
        desk: &Desk,
        input: &mut DriverInput,
    ) {
        let mine = Other::of(&car.body, &car.setup.hull);
        // (How soon each is there: nearer than so, it's looked at.)
        let soon = |seen: &Seen| {
            let to = mine.at - seen.car.at;
            let far = to.length();
            let gap = far - mine.half_length - seen.car.half_length;
            let closing = (seen.car.velocity - mine.velocity).dot(to) / far.max(1e-3);
            let level = (seen.height - car.body.position.y).abs() < 2.5;
            // (Straight behind and hardly faster it follows whatever this does.)
            let behind = to.dot(mine.forward) > mine.half_length + seen.car.half_length
                && seen.car.forward.dot(mine.forward) > 0.8
                && closing < FASTER;
            (level && !behind && gap < NEAR + SOON * closing.max(0.0))
                .then_some(gap.max(0.0) / closing.max(2.0))
        };
        let mut near: Vec<(f32, &(Seen, Able))> = (them.iter())
            .filter_map(|one| Some((soon(&one.0)?, one)))
            .collect();
        let speed = car.forward_speed();
        let fit = self.step >= self.leaves
            && speed > SLOW
            && !self.roam.moves()
            && car.drivetrain.selected_gear() > 0;
        let (Some(pace), false, true) = (self.roam.pace(), near.is_empty(), fit) else {
            (self.dodge.asked, self.dodge.choice) = (None, None);
            self.dodge.seen.clear();
            return;
        };
        if self.step > self.dodge.near {
            self.dodge.times += 1;
        }
        self.dodge.near = self.step + (2.0 / STEP) as u64;
        if (self.step + 5 * u64::from(self.id)).is_multiple_of(THINK) {
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            near.truncate(CHASERS);
            let time = THINK as f32 * STEP;
            let turns = |seen: &Seen| {
                let was = self.dodge.seen.iter().find(|(id, _)| *id == seen.id);
                was.map_or(0.0, |(_, was)| {
                    let theirs = seen.car.velocity.normalize_or_zero();
                    -was.normalize_or_zero().perp_dot(theirs) / time
                })
            };
            if self.dodge.asked.is_none() {
                let looked: Vec<PlayerId> = near.iter().map(|(_, one)| one.0.id).collect();
                let mut others: Vec<Other> = (them.iter())
                    .filter(|(seen, _)| !looked.contains(&seen.id))
                    .filter(|(seen, _)| (seen.height - car.body.position.y).abs() < 2.5)
                    .map(|(seen, _)| seen.car)
                    .chain(
                        (self.traffic.iter())
                            .filter(|there| (there.height - car.body.position.y).abs() < 2.5)
                            .map(|there| there.car),
                    )
                    .filter(|other| other.at.distance_squared(mine.at) < MINDS * MINDS)
                    .collect();
                others.sort_by(|a, b| {
                    let far = |other: &Other| other.at.distance_squared(mine.at);
                    far(a).total_cmp(&far(b))
                });
                others.truncate(MOST);
                let look = Look {
                    me: (
                        Body::of(&mine, car.body.angular_velocity.y),
                        Able::of(pace, &mine),
                        Pose::of(car).height,
                    ),
                    on: self.roam.on(),
                    legs: self.roam.ahead().collect(),
                    them: (near.iter())
                        .map(|(_, (seen, able))| (Body::of(&seen.car, turns(seen)), *able))
                        .collect(),
                    others,
                    was: self.dodge.choice,
                    step: self.step + TAKES,
                    seed: seed ^ maths::splitmix(self.dodge.times ^ u64::from(self.id) << 32),
                };
                let net = self.roam.net().clone();
                let work = desk.give(move || look.choose(&net));
                self.dodge.asked = Some((self.step + TAKES, work));
            }
            let saw = near.iter().map(|(_, one)| (one.0.id, one.0.car.velocity));
            self.dodge.seen = saw.collect();
        }
        if let Some((due, work)) = &mut self.dodge.asked
            && self.step >= *due
        {
            match work.take() {
                Ok(choice) => {
                    self.dodge.choice = *choice;
                    self.dodge.asked = None;
                }
                Err(Not::Yet) => {}
                Err(Not::Ever) => self.dodge.asked = None,
            }
        }
        if let Some(choice) = self.dodge.choice {
            steers_by(car, (choice.bend, choice.pull), input);
        }
    }
}
