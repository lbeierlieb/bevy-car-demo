//! The last metres into a car that drives, where a touch counts ("Tag them", Infected): a short look ahead in
//! place of one aim.
//!
//! What a car can do next is a fixed number of choices of wheel and pedals (`BENDS`, `PULLS`). Each is played
//! forward for `LOOK` steps of `DT` against each thing the other could do in that time (`theirs`: on
//! along its road, braking, swerving to either side now or a little later), with what both cars really can at their
//! speed on the ground there (`Body::step`, `Able`). It's only bound to its choice for the first `HOLD` steps: from
//! then on it goes after what the other has done by then (`pursues`), as it will once it sees it. The best choice is
//! the one that leaves the other the least, whichever way it goes: by how it goes on the whole and by the
//! worst of it (`WORST`). Nobody knows what the other is about to do, only what it could.
//!
//! By "Stop them" a touch is worth what it does to the other (`Aim`): how much speed that loses, how far it's
//! thrown off its way and into what.
//!
//! What stands there, water, banks and what else drives there count for both: a swerve the other has no room
//! for isn't one, a chaser that would run into something first has nothing of its touch (`Ways`).
//!
//! The look is done at the `Desk` every `THINK` steps and taken up `TAKES` steps later, the cars one after the other;
//! it's as much work each time. A choice stays until another is clearly better (`KEPT`). While too little of
//! what the other could do ends in a touch (`BEGINS`, `GOES_ON`), the car drives as its `Driver` says, which is the
//! better way to come nearer.

use bevy::prelude::*;

use super::chase::{BANK, OFF_ROAD, Player, STANDS, Seen};
use super::manoeuvre::{Pose, Standing};
use super::net::{Net, Pace};
use super::roam::{Desk, Not, Work};
use super::verge::drivable;
use super::{Other, STEP};
use crate::car::{Car, DriverInput};
use crate::maths;
use crate::net::protocol::PlayerId;
use crate::physics::surface::Surface;
use crate::road_graph::{Leg, OnRoad};

/// It looks so often (steps), taken up so many after.
const THINK: u64 = 12;
const TAKES: u64 = 6;
/// It looks ahead in steps so long (s), so many; its choice holds for the first of them, and what's there is looked
/// at every so many.
pub(super) const DT: f32 = 0.1;
pub(super) const LOOK: usize = 20;
const HOLD: usize = 3;
pub(super) const EVERY: usize = 2;
/// The choices of wheel: beside the bend straight after the other, so much of what its tires hold; and of
/// pedals: flat out or braking.
const BENDS: [f32; 7] = [-1.2, -0.6, -0.25, 0.0, 0.25, 0.6, 1.2];
const PULLS: [f32; 2] = [1.0, -1.0];
/// More than `Grip` counts on, by so much: what a car holds for a moment.
const PUSH: f32 = 1.15;
/// How much of the way to another bend a car turns in a step.
const TURNS: f32 = 0.45;
/// In a bend that takes all the grip so much of it is left for the pedals.
const LEFT_OVER: f32 = 0.3;

/// Near enough to look: so many metres between them, and what they close in so long (s).
pub(super) const NEAR: f32 = 10.0;
pub(super) const SOON: f32 = 2.3;
/// It goes for it once so much of what the other could do ends in a touch, and lets go under so much.
const BEGINS: f32 = 0.25;
const GOES_ON: f32 = 0.1;
/// The choice it has counts for so much less (of 1: a miss).
const KEPT: f32 = 0.06;
/// So much of a choice's cost is the worst of what the other could do.
const WORST: f32 = 0.4;
/// A touch costs so much each second until it's there; a miss 1, so much more for each metre missed by
/// (at most `WIDE` m), for running into something at speed after it, and for facing away from the other in the end.
const LATER: f32 = 0.15;
const MISSED: f32 = 0.1;
const WIDE: f32 = 4.0;
const CRASHES: f32 = 0.8;
const AWAY: f32 = 0.25;
/// Running into something so fast (m/s) is all of `CRASHES`.
pub(super) const HARD: f32 = 12.0;

/// One that only touches the other costs so much of a miss where it's to do something to it (`Aim::worth`), and is
/// no hit under so much of it.
const DULL: f32 = 0.7;
const DOES: f32 = 0.35;
/// A hit does all it's to once it changes the other's speed by so much (m/s), its tail pushed round counting for so
/// much more; a push by so much. Pushing, it's to lose less than so much itself (`impact::LOST`).
const THROWS: f32 = 9.0;
const PUSHES: f32 = 2.5;
const TURNS_IT: f32 = 0.7;
const SPARES: f32 = 5.5;
/// Thrown into something it's worth so much more; looked at so long after (s).
const INTO: f32 = 0.25;
const THROWN: f32 = 0.6;
/// This near (m) they touch already: what counts is how it pushes on.
const TOUCHES: f32 = 0.15;

/// How likely it goes on, brakes, and swerves to each side now and later.
const ON: f32 = 0.28;
const BRAKES: f32 = 0.16;
const SWERVES: f32 = 0.14;
/// It swerves later after so many steps; for so many of them, as far as there's room.
const LATE: usize = 5;
const FOR: [usize; 3] = [5, 3, 2];

/// Its road is looked at every so many metres, at so many places.
pub(super) const GAP: f32 = 4.0;
const PLACES: usize = 24;
/// Others this near (m) are minded, so many at most, with so much room (m).
pub(super) const MINDS: f32 = 70.0;
pub(super) const MOST: usize = 8;
const ROOM: f32 = 0.3;

/// What stands there is gathered within so far (m).
pub(super) const STANDS_ABOUT: f32 = 70.0;

/// The other standing for so long (s) is driven at slowly (`Player::ram`).
const STOOD: f32 = 0.7;
/// Getting nowhere by it for so long (s) it leaves it for so long (s).
const NOWHERE: f32 = 1.5;
const LEAVES: f32 = 4.0;

/// What a touch is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Aim {
    /// It's all that counts.
    #[default]
    Touch,
    /// As hard as throws the other off its way or stops it, whatever that does to this one: others are near
    /// enough to use it.
    Hit,
    /// To push it about, going on with it: alone.
    Push,
}

impl Aim {
    /// What a touch is worth (0 to 1) as both move: how much of its speed the other loses, how far it's thrown to
    /// a side, and how its tail is pushed round. Pushed on the way it goes, it loses nothing.
    fn worth(self, (me, half): (&Body, Vec2), (him, other): (&Body, Vec2)) -> f32 {
        if self == Self::Touch {
            return 1.0;
        }
        let way = parts(me, half, (him.at, him.forward), other).1;
        let closing = (me.velocity() - him.velocity()).dot(way).max(0.0);
        // (Both about as heavy.)
        let gains = way * closing / 2.0;
        let left = left_of(him.forward);
        let back = -gains.dot(him.forward);
        let aside = gains.dot(left).abs();
        // (How far behind its middle it's hit, of half its length.)
        let tail = -((me.at + way * half.x - him.at).dot(him.forward) / other.x).clamp(-1.0, 1.0);
        let turns = aside * if tail > 0.0 { tail } else { -0.4 * tail };
        let does = back.max(0.0) + aside + TURNS_IT * turns;
        match self {
            Self::Hit => (does / THROWS).min(1.0),
            _ => {
                let own = (me.velocity().dot(way) / closing.max(0.1)).clamp(0.0, 1.0);
                let costs = own * closing / 2.0 > SPARES;
                (does / PUSHES).min(1.0) - if costs { 0.7 } else { 0.0 }
            }
        }
    }
}

/// What a car can do: its tires sideways, braking and pulling away (m/s²), its engine (W/kg), the
/// tightest it turns (1/m) and half its box (m).
#[derive(Clone, Copy, Debug)]
pub(super) struct Able {
    pub lateral: f32,
    pub braking: f32,
    pub accel: f32,
    power: f32,
    pub tightest: f32,
    pub half: Vec2,
}

impl Able {
    pub fn of(pace: &Pace, car: &Other) -> Self {
        Self {
            lateral: pace.grip.lateral * PUSH,
            braking: pace.grip.braking * PUSH,
            accel: pace.grip.accel,
            power: pace.power,
            tightest: pace.turns.tightest,
            half: Vec2::new(car.half_length, car.half_width),
        }
    }

    /// The tightest it bends (1/m) at `speed` on ground that holds so much of asphalt.
    pub fn bends(&self, speed: f32, hold: f32) -> f32 {
        self.tightest
            .min(self.lateral * hold / (speed * speed).max(1.0))
    }
}

/// A car as it's played forward: its box's middle, the way it goes, how fast (m/s) and how it bends (1/m,
/// to the left more than 0).
#[derive(Clone, Copy, Debug)]
pub(super) struct Body {
    pub at: Vec2,
    pub forward: Vec2,
    pub speed: f32,
    pub bend: f32,
}

fn left_of(way: Vec2) -> Vec2 {
    Vec2::new(way.y, -way.x)
}

impl Body {
    /// Turning so fast (rad/s, to the left).
    pub fn of(car: &Other, turns: f32) -> Self {
        let speed = car.velocity.length();
        let forward = if speed > 4.0 {
            car.velocity / speed
        } else {
            car.forward
        };
        Self {
            at: car.at,
            forward,
            speed: if speed > 4.0 {
                speed
            } else {
                car.velocity.dot(car.forward).max(0.0)
            },
            bend: turns / speed.max(4.0),
        }
    }

    /// Steers for the bend `bend` and changes its speed by `pull` (m/s²) for `dt` (s), as far as it's
    /// `able` to on ground that holds so much of asphalt.
    pub fn step(&mut self, able: &Able, hold: f32, bend: f32, pull: f32, dt: f32) {
        let most = able.bends(self.speed, hold);
        self.bend += (bend.clamp(-most, most) - self.bend) * TURNS * (dt / DT);
        let takes = self.speed * self.speed * self.bend / (able.lateral * hold);
        let left = (1.0 - (takes * takes).min(1.0)).sqrt().max(LEFT_OVER) * hold;
        let most = (able.accel * left).min(able.power / self.speed.max(1.0));
        let pull = pull.clamp(-able.braking * left, most);
        self.speed = (self.speed + pull * dt).max(0.0);
        let on = self.speed * dt;
        self.forward =
            (self.forward + left_of(self.forward) * self.bend * on).normalize_or(self.forward);
        self.at += self.forward * on;
    }

    pub fn velocity(&self) -> Vec2 {
        self.forward * self.speed
    }

    /// The bend that takes it to `aim` (1/m).
    fn bend_to(&self, aim: Vec2) -> f32 {
        // (Its rear axle follows the arc.)
        let to = aim - self.at + self.forward * 1.3;
        2.0 * to.dot(left_of(self.forward)) / to.length_squared().max(4.0)
    }
}

/// How far apart the boxes are (m, along the axis that parts them the most; less than 0: they
/// touch).
pub(super) fn gap(a: &Body, half: Vec2, other_at: (Vec2, Vec2), other: Vec2) -> f32 {
    parts(a, half, other_at, other).0
}

/// The same, and that axis, from the one to the other.
fn parts(a: &Body, half: Vec2, (at, forward): (Vec2, Vec2), other: Vec2) -> (f32, Vec2) {
    let to = at - a.at;
    let (c, s) = (
        a.forward.dot(forward).abs(),
        a.forward.perp_dot(forward).abs(),
    );
    let mine = Vec2::new(to.dot(a.forward), to.perp_dot(a.forward)).abs()
        - half
        - Vec2::new(other.x * c + other.y * s, other.x * s + other.y * c);
    let theirs = Vec2::new(to.dot(forward), to.perp_dot(forward)).abs()
        - other
        - Vec2::new(half.x * c + half.y * s, half.x * s + half.y * c);
    let axes = [
        (mine.x, a.forward),
        (mine.y, left_of(a.forward)),
        (theirs.x, forward),
        (theirs.y, left_of(forward)),
    ];
    let mut most = axes[0];
    for axis in axes {
        if axis.0 > most.0 {
            most = axis;
        }
    }
    let way = most.1 * if to.dot(most.1) < 0.0 { -1.0 } else { 1.0 };
    (most.0, way)
}

/// The way of the road a car is on, from there on: points `GAP` apart, and how far to its left the car is
/// (m).
pub(super) struct Road {
    pub points: Vec<Vec2>,
    pub offset: f32,
}

impl Road {
    pub fn of(net: &Net, body: &Body, height: f32) -> Option<Self> {
        let along = |on: OnRoad| {
            let way = net.graph.stretches[on.stretch as usize].way(on.s);
            way.dot(body.forward)
        };
        let beside = (net.near(body.at, 10.0).into_iter())
            .filter(|b| b.off < b.width / 2.0 + 1.0 && along(b.on).abs() > 0.8)
            .filter(|b| net.is_at(b.on, height))
            .min_by(|a, b| a.off.total_cmp(&b.off))?;
        let leg = Leg {
            stretch: beside.on.stretch,
            forward: along(beside.on) > 0.0,
        };
        let length = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
        // (Metres along the leg.)
        let s = if leg.forward {
            beside.on.s
        } else {
            length(leg) - beside.on.s
        };
        Some(Self::along(net, body, (leg, s), |leg| net.straight_on(leg)))
    }

    /// The same from `s` metres along `leg`, going on from each as `next` says.
    pub fn along(
        net: &Net,
        body: &Body,
        (mut leg, mut s): (Leg, f32),
        next: impl Fn(Leg) -> Option<Leg>,
    ) -> Self {
        let length = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
        let mut points: Vec<Vec2> = Vec::with_capacity(PLACES);
        while points.len() < PLACES {
            if s > length(leg) {
                let over = s - length(leg);
                match next(leg) {
                    Some(next) if length(next) > 0.1 => {
                        (leg, s) = (next, over);
                        continue;
                    }
                    // (Straight on past its end.)
                    _ => {
                        let last = points.last().copied().unwrap_or(body.at);
                        let way = net.way(leg, net.end(leg));
                        points.push(last + way * GAP);
                    }
                }
            } else {
                let stretch = leg.stretch;
                let on = if leg.forward { s } else { length(leg) - s };
                points.push(net.point(OnRoad { stretch, s: on }));
            }
            s += GAP;
        }
        let way = (points[1] - points[0]).normalize_or(body.forward);
        Self {
            offset: (body.at - points[0]).dot(left_of(way)),
            points,
        }
    }

    /// The bend that keeps a car on it, `s` metres from where it began, so far to the left (m).
    pub fn bend(&self, body: &Body, s: f32, offset: f32) -> f32 {
        let ahead = (s + 4.0 + 0.5 * body.speed) / GAP;
        let i = (ahead as usize).min(self.points.len() - 2);
        let way = self.points[i + 1] - self.points[i];
        let on = self.points[i] + way * (ahead - i as f32);
        body.bend_to(on + left_of(way.normalize_or(body.forward)) * offset)
    }

    /// How far to its left `at` is, `s` metres along (m).
    pub fn beside(&self, at: Vec2, s: f32) -> f32 {
        let i = ((s / GAP) as usize).min(self.points.len() - 2);
        let way = (self.points[i + 1] - self.points[i]).normalize_or_zero();
        (at - self.points[i]).dot(left_of(way))
    }
}

/// What there is round them: the roads and what stands there, and what else drives there.
pub(super) struct Ways<'a> {
    pub net: &'a Net,
    pub standing: Standing,
    pub others: &'a [Other],
}

impl Ways<'_> {
    /// The ground a car with such a box (half, m) is on at `body`, `metres` on from ground so high (m):
    /// how much of asphalt's grip it holds, how high it is, and whether it's open ground. None where it can't be.
    pub fn ground(
        &self,
        body: &Body,
        half: Vec2,
        height: f32,
        metres: f32,
    ) -> Option<(f32, f32, bool)> {
        let ground = (self.net.terrain).ground(body.at.x, body.at.y, height + 0.5);
        let high = ground.height;
        if (high - height).abs() > BANK * metres + 0.15
            || !drivable(ground.surface)
            || self
                .standing
                .touches((body.at, body.forward), half, high + 0.5)
        {
            return None;
        }
        let open = matches!(
            ground.surface,
            Surface::Grass | Surface::Field | Surface::Turf
        );
        Some((ground.surface.grip(), high, open))
    }

    /// Whether `him`, hit there by a car, ends where it can't drive on.
    fn thrown(&self, me: &Body, half: Vec2, him: &Body, able: &Able, height: f32) -> bool {
        let way = parts(me, half, (him.at, him.forward), able.half).1;
        let closing = (me.velocity() - him.velocity()).dot(way).max(0.0);
        let at = him.at + (him.velocity() + way * closing / 2.0) * THROWN;
        let there = Body { at, ..*him };
        let metres = him.at.distance(at);
        self.ground(&there, able.half, height, metres).is_none()
    }

    /// How fast a car would run into one of the others at `body` after `time` (s; none: into none, m/s).
    pub fn others(&self, body: &Body, half: Vec2, time: f32) -> Option<f32> {
        (self.others.iter())
            .filter(|other| {
                let at = other.at + other.velocity * time;
                let box_of = Vec2::new(other.half_length, other.half_width);
                let near = half.x + box_of.x + 1.0;
                at.distance_squared(body.at) < near * near
                    && gap(body, half + ROOM, (at, other.forward), box_of) < 0.0
            })
            .map(|other| (other.velocity - body.velocity()).length())
            .reduce(f32::max)
    }
}

/// One thing the other could do: where it is at each step, and how likely it's that.
struct Could {
    bodies: [Body; LOOK + 1],
    likely: f32,
}

/// All the other could do from `body` on (`gains`: how its speed changes now, m/s²).
fn theirs(ways: &Ways, able: &Able, (body, height): (Body, f32), gains: f32) -> Vec<Could> {
    let road = Road::of(ways.net, &body, height);
    // One way on: swerving to a side (1 left, -1 right) from a step on for so many, or braking.
    let play = |swerve: Option<(f32, usize, usize)>, brakes: bool| {
        let mut bodies = [body; LOOK + 1];
        let (mut now, mut s, mut hold, mut high) = (body, 0.0, 1.0, height);
        let mut offset = road.as_ref().map_or(0.0, |road| road.offset);
        let mut free = LOOK;
        for i in 0..LOOK {
            let on = match &road {
                Some(road) => road.bend(&now, s, offset),
                // (On open ground: the bend it's in, opening.)
                None => body.bend * (1.0 - i as f32 / 10.0).max(0.0),
            };
            let swerving = swerve.filter(|&(_, from, count)| (from..from + count).contains(&i));
            let bend = match swerving {
                Some((side, ..)) => side * able.tightest,
                None => on,
            };
            let pull = match () {
                _ if brakes => -able.braking,
                // (As it does now, for a little.)
                _ if i < 5 => gains,
                _ => gains.max(0.0) + 0.5,
            };
            now.step(able, hold, bend, pull, DT);
            s += now.speed * DT;
            if swerving.is_some()
                && let Some(road) = &road
            {
                offset = road.beside(now.at, s);
            }
            bodies[i + 1] = now;
            if i % EVERY == 1 && free == LOOK {
                let metres = now.speed * DT * EVERY as f32;
                match ways.ground(&now, able.half, high, metres) {
                    Some((holds, height, _))
                        if ways
                            .others(&now, able.half - ROOM, (i + 1) as f32 * DT)
                            .is_none() =>
                    {
                        (hold, high) = (holds, height);
                    }
                    _ => free = i,
                }
            }
        }
        (bodies, free)
    };
    let mut all = Vec::with_capacity(6);
    let (bodies, _) = play(None, false);
    let likely = ON;
    all.push(Could { bodies, likely });
    let (bodies, _) = play(None, true);
    let likely = BRAKES;
    all.push(Could { bodies, likely });
    for from in [0, LATE] {
        for side in [1.0, -1.0] {
            // (As far as there's room.)
            let room = FOR.into_iter().find_map(|count| {
                let (bodies, free) = play(Some((side, from, count)), false);
                (free > from + count + 4).then_some(bodies)
            });
            let likely = SWERVES;
            all.extend(room.map(|bodies| Could { bodies, likely }));
        }
    }
    all
}

/// How a car goes after the other as that goes now: the bend (1/m) and the pull (m/s²).
pub(super) fn pursues(me: &Body, able: &Able, him: &Body) -> (f32, f32) {
    let to = him.at - me.at;
    let far = to.length();
    let closing = -(him.velocity() - me.velocity()).dot(to) / far.max(1e-3);
    let time = (far / closing.max(3.0)).min(1.2);
    let sideways = left_of(him.forward) * him.speed * him.speed * him.bend;
    let aim = him.at + him.velocity() * time + sideways * (0.5 * time * time.min(0.8));
    let bend = me.bend_to(aim);
    let most = able.bends(me.speed, 1.0);
    let pull = if bend.abs() > 1.2 * most {
        -0.6 * able.braking
    } else {
        able.accel
    };
    (bend, pull)
}

/// What a car does next: the bend it steers for (1/m), its pedals (1 flat out, -1 braking), which of the
/// choices that is, and how much of what the other could do ends in a touch.
#[derive(Clone, Copy, Debug)]
pub(super) struct Choice {
    pub bend: f32,
    pub pull: f32,
    which: usize,
    pub hits: f32,
    /// How far it's been over open ground (m).
    open: f32,
}

/// What it looks at: both cars as they are, what they're able to and how high they are (m).
struct Look {
    me: (Body, Able, f32),
    him: (Body, Able, f32),
    /// How the other's speed changes (m/s²).
    gains: f32,
    /// How far this one had been over open ground as it last looked (m).
    open: f32,
    others: Vec<Other>,
    aim: Aim,
    /// The choice it has.
    was: Option<Choice>,
}

impl Look {
    /// The best choice.
    fn choose(&self, net: &Net) -> Choice {
        let (at, to) = (self.me.0.at, self.him.0.at);
        let far = |body: &Body| body.speed * (LOOK as f32 * DT) + 6.0;
        let reach = at.distance(to) / 2.0 + far(&self.me.0).max(far(&self.him.0));
        let ways = Ways {
            net,
            standing: Standing::about(net, (at + to) / 2.0, reach.min(STANDS_ABOUT), 3.0),
            others: &self.others,
        };
        let (mut me, able, height) = self.me;
        let (mut him, theirs_able, their_height) = self.him;
        // (Both as they are once it's taken up.)
        let late = TAKES as f32 * STEP;
        let (bend, pull) = self
            .was
            .map_or((me.bend, 0.0), |was| (was.bend, was.pull * able.accel));
        me.step(&able, 1.0, bend, pull, late);
        him.step(&theirs_able, 1.0, him.bend, self.gains, late);
        let open = match ways.ground(&me, able.half, height, 1.0) {
            Some((.., true)) => self.open + me.speed * THINK as f32 * STEP,
            _ => 0.0,
        };
        let could = theirs(&ways, &theirs_able, (him, their_height), self.gains);
        let all: f32 = could.iter().map(|could| could.likely).sum();
        let (straight, _) = pursues(&me, &able, &him);
        let most = able.bends(me.speed, 1.0);
        let mut best: Option<(f32, Choice)> = None;
        let near = gap(&me, able.half, (him.at, him.forward), theirs_able.half) < TOUCHES;
        // (Pushing on, what counts is where that goes.)
        let from = if near && self.aim == Aim::Push {
            HOLD - 1
        } else {
            0
        };
        let choices = BENDS
            .iter()
            .flat_map(|&aside| PULLS.map(|pull| (aside, pull)));
        for (which, (aside, pull)) in choices.enumerate() {
            let bend = straight.clamp(-most, most) + aside * most;
            let (mut cost, mut worst, mut hits) = (0.0, 0.0f32, 0.0);
            // (What it does until it sees more is the same whatever the other does.)
            let first = Played::first(&ways, &able, (me, height, open), (bend, pull));
            for could in &could {
                let (costs, touches) =
                    first.against(&ways, &able, could, &theirs_able, (self.aim, from));
                cost += could.likely / all * costs;
                worst = worst.max(costs);
                hits += if touches { could.likely / all } else { 0.0 };
            }
            let kept = self.was.is_some_and(|was| was.which == which);
            let cost = cost + WORST * worst - if kept { KEPT } else { 0.0 };
            if best.is_none_or(|(least, _)| cost < least) {
                let choice = Choice {
                    bend,
                    pull,
                    which,
                    hits,
                    open,
                };
                best = Some((cost, choice));
            }
        }
        best.unwrap().1
    }
}

/// The chaser on its way by one choice.
#[derive(Clone, Copy)]
struct Played {
    /// Where it is after each step it's bound to its choice.
    bodies: [Body; HOLD],
    hold: f32,
    high: f32,
    /// Over open ground for so far (m).
    open: f32,
    /// Ran into something by then, so fast (m/s).
    crashed: Option<(usize, f32)>,
}

impl Played {
    fn first(
        ways: &Ways,
        able: &Able,
        (me, height, open): (Body, f32, f32),
        (bend, pull): (f32, f32),
    ) -> Self {
        let mut played = Self {
            bodies: [me; HOLD],
            hold: 1.0,
            high: height,
            open,
            crashed: None,
        };
        let mut now = me;
        let pull = if pull > 0.0 {
            able.accel
        } else {
            -able.braking
        };
        for i in 0..HOLD {
            now.step(able, played.hold, bend, pull, DT);
            played.bodies[i] = now;
            played.looks(ways, able, &now, i);
        }
        played
    }

    /// Looks at what's there after the step `i`.
    fn looks(&mut self, ways: &Ways, able: &Able, now: &Body, i: usize) {
        if self.crashed.is_some() {
            return;
        }
        if let Some(hard) = ways.others(now, able.half, (i + 1) as f32 * DT) {
            self.crashed = Some((i, hard));
            return;
        }
        if i % EVERY != 1 {
            return;
        }
        let metres = now.speed * DT * EVERY as f32;
        match ways.ground(now, able.half, self.high, metres) {
            Some((hold, high, open)) => {
                self.open = if open { self.open + metres } else { 0.0 };
                (self.hold, self.high) = (hold, high);
                if self.open > OFF_ROAD {
                    self.crashed = Some((i, now.speed));
                }
            }
            None => self.crashed = Some((i, now.speed)),
        }
    }

    /// What it costs if the other does that, and whether it ends in a touch that does what it's to
    /// (`from`: a touch counts from that step on.)
    fn against(
        &self,
        ways: &Ways,
        able: &Able,
        could: &Could,
        other: &Able,
        (aim, from): (Aim, usize),
    ) -> (f32, bool) {
        let half = other.half;
        let mut played = *self;
        let mut now = self.bodies[HOLD - 1];
        let mut least = f32::INFINITY;
        let mut missed = false;
        for i in 0..LOOK {
            let him = &could.bodies[i + 1];
            if i < HOLD {
                now = self.bodies[i];
            } else {
                // (After what it saw of it a step ago.)
                let (bend, pull) = if missed {
                    (0.0, -able.braking)
                } else {
                    pursues(&now, able, &could.bodies[i - 1])
                };
                now.step(able, played.hold, bend, pull, DT);
                played.looks(ways, able, &now, i);
            }
            if played.crashed.is_some_and(|(at, _)| at <= i) {
                break;
            }
            let apart = gap(&now, able.half, (him.at, him.forward), half);
            if apart < 0.0 && i >= from {
                let time = LATER * (i + 1) as f32 * DT;
                if aim == Aim::Touch {
                    return (time, true);
                }
                let mut worth = aim.worth((&now, able.half), (him, half));
                if worth > DOES && ways.thrown(&now, able.half, him, other, played.high) {
                    worth = (worth + INTO).min(1.0);
                }
                return (time + DULL * (1.0 - worth), worth > DOES);
            }
            missed |= apart > least + 1.5 && (him.at - now.at).dot(now.forward) < 0.0;
            least = least.min(apart);
        }
        let to = (could.bodies[LOOK].at - now.at).normalize_or(now.forward);
        let crash = (played.crashed).map_or(0.0, |(_, hard)| (hard / HARD).min(1.0));
        let cost = 1.0
            + MISSED * least.clamp(0.0, WIDE)
            + CRASHES * crash
            + AWAY * (1.0 - now.forward.dot(to)) / 2.0;
        (cost, false)
    }
}

/// A chaser's look ahead as it goes on.
#[derive(Default)]
pub(super) struct Attack {
    /// Who it was after as it last looked, and how that moved (m/s).
    seen: Option<(PlayerId, Vec2)>,
    /// For how long the other has stood (s).
    stood: f32,
    asked: Option<(u64, Work<Choice>)>,
    choice: Option<Choice>,
    aim: Aim,
    open: f32,
}

impl Attack {
    /// Whether it goes for the other by its look ahead.
    pub fn goes(&self) -> bool {
        self.choice.is_some()
    }
}

impl Player {
    /// The last metres into `target`, which is able to that much, where a touch is all that counts:
    /// `input` goes for it once that's likely enough. With another `aim` the touch is to do something too.
    pub(super) fn attack(
        &mut self,
        car: &Car,
        (target, able): (&Seen, Option<Able>),
        aim: Aim,
        desk: &Desk,
        input: &mut DriverInput,
    ) {
        let theirs = target.car.velocity;
        if self.attack.aim != aim {
            self.attack.aim = aim;
            (self.attack.choice, self.attack.asked) = (None, None);
        }
        self.attack.stood = if theirs.length() < STANDS {
            self.attack.stood + STEP
        } else {
            0.0
        };
        if self.attack.stood > STOOD {
            (self.attack.choice, self.attack.asked) = (None, None);
            self.ram(car, target, input);
            return;
        }
        let mine = Other::of(&car.body, &car.setup.hull);
        let to = target.car.at - mine.at;
        let far = to.length();
        let gap = far - mine.half_length - target.car.half_length;
        let closing = (mine.velocity - theirs).dot(to) / far.max(1e-3);
        let level = (target.height - car.body.position.y).abs() < 2.5;
        let near = gap < NEAR + SOON * closing.max(0.0);
        let (Some(able), Some(pace)) = (able, self.roam.pace()) else {
            return;
        };
        if !near || !level || self.step < self.leaves || car.drivetrain.selected_gear() < 1 {
            (self.attack.choice, self.attack.asked) = (None, None);
            self.attack.seen = None;
            self.attack.open = 0.0;
            return;
        }
        if (self.step + 5 * u64::from(self.id)).is_multiple_of(THINK) {
            // (How it turns and gains is by how it moved a moment ago.)
            let was = (self.attack.seen).filter(|(id, _)| *id == target.id);
            let (turns, gains) = was.map_or((0.0, 0.0), |(_, was)| {
                let time = THINK as f32 * STEP;
                let turned = was.normalize_or_zero().perp_dot(theirs.normalize_or_zero());
                (-turned / time, (theirs.length() - was.length()) / time)
            });
            self.attack.seen = Some((target.id, theirs));
            if self.attack.asked.is_none() {
                let mut others: Vec<Other> = (self.others.iter().copied())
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
                    him: (Body::of(&target.car, turns), able, target.height),
                    gains: gains.clamp(-10.0, 6.0),
                    open: self.attack.open,
                    others,
                    aim,
                    was: self.attack.choice,
                };
                let net = self.roam.net().clone();
                let work = desk.give(move || look.choose(&net));
                self.attack.asked = Some((self.step + TAKES, work));
            }
        }
        if let Some((due, work)) = &mut self.attack.asked
            && self.step >= *due
        {
            match work.take() {
                Ok(choice) => {
                    let least = if self.attack.choice.is_some() {
                        GOES_ON
                    } else {
                        BEGINS
                    };
                    self.attack.open = choice.open;
                    self.attack.choice = Some(*choice).filter(|choice| choice.hits > least);
                    self.attack.asked = None;
                }
                Err(Not::Yet) => {}
                Err(Not::Ever) => self.attack.asked = None,
            }
        }
        if let Some(choice) = self.attack.choice {
            self.goes_by(car, &choice, input);
        }
    }

    /// `input` drives by `choice`.
    fn goes_by(&mut self, car: &Car, choice: &Choice, input: &mut DriverInput) {
        steers_by(car, (choice.bend, choice.pull), input);
        let speed = car.forward_speed();
        self.ramming = true;
        self.nowhere = if speed < 0.5 {
            self.nowhere + STEP
        } else {
            0.0
        };
        if self.nowhere > NOWHERE {
            self.nowhere = 0.0;
            self.leaves = self.step + (LEAVES / STEP) as u64;
        }
    }
}

/// `input` steers for the bend (1/m), flat out or braking (1, -1).
pub(super) fn steers_by(car: &Car, (bend, pull): (f32, f32), input: &mut DriverInput) {
    let speed = car.forward_speed();
    let wheelbase = car.setup.rear_z - car.setup.front_z;
    let turns = speed * bend;
    let turning = car.body.angular_velocity.y;
    let wheel = maths::atan(wheelbase * bend) - super::YAW_DAMPING * (turning - turns);
    input.steer = (wheel / car.setup.max_steer).clamp(-1.0, 1.0);
    if pull > 0.0 {
        // (Easing off as its tail comes round.)
        let left = left_of(Pose::of(car).forward);
        let slip = maths::atan(car.body.velocity.xz().dot(left).abs() / speed.abs().max(3.0));
        let share =
            |(from, to): (f32, f32), of: f32| 1.0 - ((of - from) / (to - from)).clamp(0.0, 1.0);
        let over = turning.abs() - turns.abs();
        input.throttle = share(super::SLIDE_EASE, slip).min(share(super::YAW_EASE, over));
        input.brake = 0.0;
    } else {
        (input.throttle, input.brake) = (0.0, 0.9);
    }
}

#[cfg(test)]
mod tests;
