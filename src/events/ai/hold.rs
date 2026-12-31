//! Holding a car that's been stopped ("Stop them"): a hunter by it goes where it leaves it the least room to get out.
//!
//! What it could leave by is a fixed number of arcs, forwards and back (`ways`), each as long as nothing's in it:
//! what stands there, banks, ditches and the other hunters are as good as another car in its way. Where this hunter can
//! get by an arc of its own is looked at the same way, and the place that takes the most from the other is gone
//! to (`Look::choose`), or it stays and has its brakes on: one that holds it already doesn't move off, one pushed
//! away goes back against it, forwards or in reverse, and one that would add nothing keeps out of it.
//!
//! The look is done at the `Desk` every `THINK` steps and taken up `TAKES` later, as much work each time.

use bevy::prelude::*;

use super::chase::{Player, Seen};
use super::hunt::between;
use super::hunted::turned;
use super::manoeuvre::{Pose, Shape, Standing};
use super::net::Net;
use super::roam::{Desk, Not, Work, wet_of};
use super::verge::drivable;
use super::{Other, REVERSE_SPEED_SHIFT, SHIFT_AGAIN, STEP};
use crate::car::{Car, DriverInput};

/// It looks so often (steps), taken up so many after.
const THINK: u64 = 12;
const TAKES: u64 = 6;
/// The arcs, of so much of a car's lock, forwards and back.
const LOCKS: [f32; 5] = [0.0, 0.5, -0.5, 1.0, -1.0];
/// The other's are looked along every so far (m), at so many places; this one's likewise.
const ALONG: f32 = 0.6;
const PLACES: usize = 15;
const MOVES: f32 = 0.5;
const MOVED: usize = 18;
/// From farther off its steps are longer: a share of how far it is, up to so much (m).
const OF_IT: f32 = 0.08;
const LONGEST: f32 = 1.4;
/// Up to this steep (m a metre).
const STEEP: f32 = 0.3;
/// The other's rear axle is so far behind its middle (m), and it turns in this at the least (m).
const AXLE: f32 = 1.25;
const TURNS_IN: f32 = 5.0;

/// Each metre it drives costs so much of the room it takes (m), changing between forwards and back so much, and
/// each metre it's farther than `BY` from the other (less where that has less than `OPEN` left).
/// It stays unless going is worth so much.
const DRIVES: f32 = 0.05;
const CHANGES: f32 = 0.7;
const FARTHER: f32 = 0.4;
const BY: f32 = 1.0;
const OPEN: f32 = 3.0;
const WORTH: f32 = 0.25;

/// It holds one within this (m, between them), once it's this slow itself (m/s).
pub(super) const NEAR: f32 = 25.0;
pub(super) const SLOW: f32 = 7.0;
/// The other goes on as it does for so long (s).
const GETS_ON: f32 = 0.4;
/// On the gas without getting on for so long (s) it stays where it is for so long (s).
const STANDS: f32 = 0.8;
const STAYS: f32 = 2.0;
/// Going there it's at most so fast (m/s), slowing down for the end so hard (m/s²).
const GOES: f32 = 7.0;
const SLOWS: f32 = 2.5;

/// Where it goes: by an arc of so much of its lock, so far (m; 0: it stays).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Go {
    pub back: bool,
    pub lock: f32,
    pub far: f32,
}

/// What it looks at.
pub(super) struct Look {
    pub me: (Pose, Shape),
    pub him: (Other, f32),
    /// The other hunters and the traffic there.
    pub others: Vec<Other>,
    /// The way it's going.
    pub was: Option<Go>,
}

/// How far a car gets along an arc, a place each `step` (m): `free` says whether it can be there, given how high
/// the ground was before, and how high it is.
fn arc(
    (mut pose, shape): (Pose, &Shape),
    (back, lock): (bool, f32),
    (step, count): (f32, usize),
    mut free: impl FnMut(&Pose, f32) -> Option<f32>,
) -> Vec<Pose> {
    let sign = if back { -1.0 } else { 1.0 };
    let mut poses = Vec::with_capacity(count);
    for i in 1..=count {
        pose.forward = turned(pose.forward, lock / shape.radius * step * sign);
        pose.rear += pose.forward * sign * step;
        match free(&pose, i as f32 * step) {
            Some(height) => pose.height = height,
            None => break,
        }
        poses.push(pose);
    }
    poses
}

/// What stands and what ground there is, for a car that's on it already: where that's in the woods or against a
/// wall it isn't kept from getting out.
struct Around<'a> {
    net: &'a Net,
    standing: &'a Standing,
    shape: Shape,
    /// The ground it's on is none to drive on; it touches something.
    bad: bool,
    touches: bool,
}

/// So far from where it touches something it's clear of it (m).
const CLEAR: f32 = 1.5;

impl<'a> Around<'a> {
    /// And the car there, as high as its ground.
    fn new(net: &'a Net, standing: &'a Standing, (mut pose, shape): (Pose, Shape)) -> (Self, Pose) {
        let middle = pose.rear + pose.forward * shape.ahead;
        let ground = (net.terrain).ground(middle.x, middle.y, pose.height + 1.0);
        pose.height = ground.height;
        let around = Self {
            net,
            standing,
            shape,
            bad: !drivable(ground.surface),
            touches: standing.touches((middle, pose.forward), shape.half, ground.height + 0.5),
        };
        (around, pose)
    }

    /// How high the ground under it is there, `far` from where it began and a `step` from the last place (m), if it
    /// can be there.
    fn stands(&self, pose: &Pose, far: f32, step: f32) -> Option<f32> {
        let middle = pose.rear + pose.forward * self.shape.ahead;
        let ground = (self.net.terrain).ground(middle.x, middle.y, pose.height + 0.5);
        let touches = || {
            let at = (middle, pose.forward);
            (self.standing).touches(at, self.shape.half, ground.height + 0.5)
        };
        let ok = (ground.height - pose.height).abs() < STEEP * step + 0.15
            && (self.bad || drivable(ground.surface))
            && (self.touches && far < CLEAR || !touches());
        ok.then_some(ground.height)
    }
}

/// The room left on one of the other's ways (m), one at `pose` in it too.
fn left(way: &[Other], (pose, shape, began): (&Pose, &Shape, f32)) -> f32 {
    let middle = pose.rear + pose.forward * shape.ahead;
    let at = way.iter().position(|there| {
        let reach = shape.half.length() + Vec2::new(there.half_length, there.half_width).length();
        middle.distance_squared(there.at) < reach * reach && {
            // (One it touches already it may leave.)
            let gap = between(pose, shape, there);
            gap < 0.05 && gap < began - 0.02
        }
    });
    at.unwrap_or(way.len()) as f32 * ALONG
}

impl Look {
    /// The other's ways out, each the boxes it'd be at, as far as it gets by what's there and the others.
    fn ways(&self, net: &Net, standing: &Standing) -> Vec<Vec<Other>> {
        let (him, height) = self.him;
        let shape = Shape {
            ahead: AXLE,
            half: Vec2::new(him.half_length, him.half_width),
            radius: TURNS_IN,
            ..self.me.1
        };
        let pose = Pose {
            rear: him.at - him.forward * AXLE,
            forward: him.forward,
            height,
        };
        let (around, pose) = Around::new(net, standing, (pose, shape));
        let began: Vec<f32> = (self.others.iter())
            .map(|other| between(&pose, &shape, other))
            .collect();
        let mut ways = Vec::with_capacity(2 * LOCKS.len());
        for back in [false, true] {
            for lock in LOCKS {
                let poses = arc(
                    (pose, &shape),
                    (back, lock),
                    (ALONG, PLACES),
                    |pose, far| {
                        let hits = self.others.iter().zip(&began).any(|(other, began)| {
                            let gap = between(pose, &shape, other);
                            gap < 0.05 && gap < began - 0.02
                        });
                        (!hits).then(|| around.stands(pose, far, ALONG))?
                    },
                );
                ways.push(
                    (poses.iter())
                        .map(|pose| Other {
                            at: pose.rear + pose.forward * AXLE,
                            forward: pose.forward,
                            ..him
                        })
                        .collect(),
                );
            }
        }
        ways
    }

    /// Where to go.
    pub fn choose(&self, net: &Net) -> Go {
        let (pose, shape) = &self.me;
        let him = self.him.0;
        let step = (OF_IT * between(pose, shape, &him)).clamp(MOVES, LONGEST);
        let reach = ALONG * PLACES as f32 + him.at.distance(pose.rear) + 3.0;
        let standing = Standing::about(net, him.at, reach, 3.0);
        let ways = self.ways(net, &standing);
        let (around, pose) = Around::new(net, &standing, (*pose, *shape));
        let pose = &pose;
        // (The room it leaves it, and how far off it is.)
        let room = |pose: &Pose| {
            let gap = between(pose, shape, &him);
            let (mut sum, mut most) = (0.0, 0.0f32);
            for way in &ways {
                let room = left(way, (pose, shape, gap));
                sum += room;
                most = most.max(room);
            }
            ((sum / ways.len() as f32 + most) / 2.0, gap)
        };
        // (With one that's shut in already it needn't be close.)
        let (now, _) = room(pose);
        let farther = FARTHER * (now / OPEN).min(1.0);
        let leaves = |pose: &Pose| {
            let (room, gap) = room(pose);
            room + farther * (gap - BY).max(0.0)
        };
        let going = self.was.filter(|was| was.far > 0.0).map(|was| was.back);
        let stays = Go {
            back: false,
            lock: 0.0,
            far: 0.0,
        };
        let mut best = (leaves(pose) - WORTH, stays);
        for back in [false, true] {
            for lock in LOCKS {
                let way = (back, lock);
                let poses = arc((*pose, shape), way, (step, MOVED), |there, far| {
                    let near = |other: &Other| {
                        let gap = between(there, shape, other);
                        gap < 0.03 && gap < between(pose, shape, other) - 0.02
                    };
                    let hits = near(&him) || self.others.iter().any(near);
                    (!hits).then(|| around.stands(there, far, step))?
                });
                // (Every other one is looked at, and the last.)
                let count = poses.len();
                for (i, there) in poses.iter().enumerate() {
                    if i % 2 == 0 && i + 1 < count {
                        continue;
                    }
                    let far = (i + 1) as f32 * step;
                    let changes = going.is_some_and(|going| going != back);
                    let cost = leaves(there) + DRIVES * far + if changes { CHANGES } else { 0.0 };
                    if cost < best.0 {
                        best = (cost, Go { back, lock, far });
                    }
                }
            }
        }
        best.1
    }
}

/// A hunter holding a car, as it goes on.
#[derive(Default)]
pub(super) struct Hold {
    asked: Option<(u64, Work<Go>)>,
    pub goes: Option<Go>,
    from: Vec2,
    since_shift: f32,
    /// For how long it's stood on the gas; until when it stays then (steps).
    stood: f32,
    stays: u64,
}

impl Player {
    /// By `target`, which is slow: `input` takes its ways out from it.
    pub(super) fn hold(&mut self, car: &Car, target: &Seen, desk: &Desk, input: &mut DriverInput) {
        let pose = Pose::of(car);
        let shape = Shape::of(&car.setup, wet_of(car));
        let step = self.step;
        let hold = &mut self.hold;
        hold.since_shift += STEP;
        if (step + 5 * u64::from(self.id)).is_multiple_of(THINK) && hold.asked.is_none() {
            let near = |other: &&Other| other.at.distance_squared(target.car.at) < 30.0 * 30.0;
            let level = target.height;
            let look = Look {
                me: (pose, shape),
                // (Where it is once this one's on its way.)
                him: (
                    Other {
                        at: target.car.at + target.car.velocity * GETS_ON,
                        ..target.car
                    },
                    target.height,
                ),
                others: (self.others.iter().copied())
                    .chain(
                        (self.traffic.iter())
                            .filter(|there| (there.height - level).abs() < 2.5)
                            .map(|there| there.car),
                    )
                    .filter(|other| near(&other))
                    .collect(),
                was: hold.goes,
            };
            let net = self.roam.net().clone();
            hold.asked = Some((step + TAKES, desk.give(move || look.choose(&net))));
        }
        if let Some((due, work)) = &mut hold.asked
            && step >= *due
        {
            match work.take() {
                Ok(go) => {
                    (hold.goes, hold.from) = (Some(*go), pose.rear);
                    hold.asked = None;
                }
                Err(Not::Yet) => {}
                Err(Not::Ever) => hold.asked = None,
            }
        }
        self.ramming = true;
        self.nowhere = 0.0;
        let mut goes = DriverInput {
            brake: 1.0,
            traction_control: true,
            abs: true,
            ..DriverInput::for_car(car)
        };
        let speed = car.forward_speed();
        if let Some(go) = hold.goes.filter(|go| go.far > 0.0 && step >= hold.stays) {
            let gear = car.drivetrain.selected_gear();
            goes.steer = go.lock;
            if (gear < 0) != go.back || gear == 0 {
                if speed.abs() < REVERSE_SPEED_SHIFT && hold.since_shift >= SHIFT_AGAIN {
                    let engine = &car.setup.engine;
                    let presses = if go.back {
                        car.drivetrain.presses_to(engine, -1)
                    } else {
                        car.drivetrain.presses_to_race(engine)
                    };
                    goes = goes.shifting(presses);
                    hold.since_shift = 0.0;
                }
            } else {
                let left = (go.far - pose.rear.distance(hold.from)).max(0.0);
                let most = (2.0 * SLOWS * left).sqrt().min(GOES);
                let speed = if go.back { -speed } else { speed };
                let pedal = 0.5 * (most - speed);
                (goes.throttle, goes.brake) = (pedal.clamp(0.0, 1.0), (-pedal).clamp(0.0, 1.0));
                hold.stood = if speed.abs() < 0.2 && goes.throttle > 0.3 {
                    hold.stood + STEP
                } else {
                    0.0
                };
                if hold.stood > STANDS {
                    hold.stood = 0.0;
                    hold.stays = step + (STAYS / STEP) as u64;
                }
                if left < 0.05 {
                    (goes.throttle, goes.brake) = (0.0, 1.0);
                }
            }
        }
        *input = goes;
    }
}

#[cfg(test)]
mod tests;
