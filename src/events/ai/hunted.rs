//! How an AI car that's hunted gets away (what it shares with the others: `chase`). It knows what's
//! on the map: where each hunter is and how fast, not what any of them means to do.
//!
//! - It weighs every way over the roads ahead (`Board::escape`): how likely it gets to the end of each
//!   leg before any hunter can be there, how much road lies open beyond it, and in how many ways. It
//!   takes the one with the most open to it, so it keeps where roads branch, and leaves a stretch while
//!   both its ends are still open. Turning round is one of the ways. A way is worth less where cars get
//!   stuck (`Net::hardship`), into a dead end or a pocket with one way in (`Net::pockets`). Of ways
//!   nearly as good as the best the round's seed has one taken (`Board::likes_turn`).
//! - With nobody near it drives calmly (`CALM`), but it never stops: slow for long it'd be caught.
//! - On the road it passes hunters where there's room (`Brain::evade`).
//! - Stopped by them, it gets out where there's the most room about it, forwards or back, and
//!   through a gap by pushing where a touch doesn't count (`Player::break_out`).

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::chase::*;
use super::manoeuvre::{Pose, Shape, touches};
use super::net::{Net, Pace, Reach, Turn};
use super::roam::{Desk, Work};
use super::verge::drivable;
use super::{Other, SHIFT_AGAIN, STEP};
use crate::car::{Car, DriverInput};
use crate::maths;
use crate::road_graph::{Leg, OnRoad};

/// The roads are looked at so far ahead (s), what lies farther counting the less (s, a third).
const AHEAD: f32 = 75.0;
const SOONER: f32 = 45.0;
/// So much in hand at a junction (s) it gets through every other time, by so much more nearly
/// always. (One behind it that comes no nearer is no danger, only what's lost of it.)
const EVEN: f32 = 2.0;
const SURE: f32 = 0.8;
/// The time in hand that makes open road worth two thirds of what it is far from all of them (s).
const FAR_OFF: f32 = 10.0;
/// Past a hunter that's there first it gets this often: where a touch counts, on a road at least so
/// wide (m); and where it doesn't.
const PAST: f32 = 0.06;
const PASSES: f32 = 5.4;
const PAST_ANY: f32 = 0.25;
/// All the other ways on from a junction count for so much of the best.
const OTHERS: f32 = 0.25;
/// Into a dead end it goes as if so seldom through it.
const NOWHERE: f32 = 0.004;
/// Into a pocket of the map with one way in it goes the more seldom the less road there is in it: at
/// so much (m) as if it were open country.
pub(super) const COUNTRY: f32 = 8000.0;
const POCKET: f32 = 0.03;
/// A turn its lock takes with no more than this much of its radius (times) to spare costs, down to
/// so little that it has to shunt: then it's worth so much.
const EASY: f32 = 1.8;
const TIGHT: f32 = 0.75;
const SHUNTS: f32 = 0.5;
/// Less with more time in hand than the first (s; by the second a third): it's lost some, not caught.
const SPARE: (f32, f32) = (6.0, 8.0);
/// The choice at a junction counts wholly this far from the last (m).
const BLOCK: f32 = 150.0;
/// The way it's on is worth so much more.
const KEPT: f32 = 1.25;
/// Each way is liked so much more or less by the round's chance: of those nearly as good as the best (no
/// less than this much of it) another is taken in another round.
const NEARLY: f32 = 0.85;
/// With nobody near it can take its pick: this much of the best is enough then, from the first to the
/// second so much in hand (s).
const PICKS: f32 = 0.3;
const UNHURRIED: (f32, f32) = (10.0, 20.0);
/// And the roads of each part of the map, so wide (m), count for this much to all of what they are: it
/// heads another way in another round.
const PART: f32 = 700.0;
const LIKED: f32 = 0.4;
/// Its way is as long as this (s).
const LONG: f32 = 40.0;
/// It's on the road its driver says, if no farther off it than this (m).
const OFF_ITS_WAY: f32 = 8.0;
/// Times within so much of each other (s) are taken for the same.
const MOMENT: f32 = 1.0;
/// Every hunter farther from it than this (s) it drives calmly, till one's nearer than this.
const CALM: (f32, f32) = (90.0, 70.0);

/// Calmly it goes no faster than this (m/s).
const CALMLY: f32 = 20.0;

/// A hunter it would meet on a leg within so long (s): one that stands there, or comes the other way
/// (no faster along it than this, m/s).
const MEETS: f32 = 12.0;
const COMES: f32 = 2.0;

/// Where a hunter is on the roads, and how fast it goes along them (m/s, forwards).
pub(super) type Met = (OnRoad, f32);

/// How sure it is of getting somewhere with so much in hand (s), as a logarithm.
fn sure(hand: f32) -> f32 {
    let short = (EVEN - hand) / SURE;
    if short > 20.0 {
        -short
    } else {
        -maths::ln(1.0 + maths::exp(short))
    }
}

/// How often it's still free once it has turned round in `takes` (s), the nearest hunter `behind`
/// it (s).
fn round(behind: f32, takes: f32) -> f32 {
    maths::exp(sure(behind - takes) - sure(behind)).max(PAST)
}

/// What the ways on are worth, and the best with when it's at its end (s).
type Beyond = (f32, Option<(Leg, f32)>);

/// What's open to the hunted.
struct Open<'a> {
    board: &'a Board,
    pace: &'a Pace,
    /// How soon a hunter can be at each junction (s).
    danger: Vec<f32>,
    tag: bool,
    /// What its chances are drawn by.
    seed: u64,
    met: Vec<Met>,
    /// The way it's on, and the turns it knows to be too tight.
    before: &'a [Leg],
    tight: &'a [Turn],
    /// What each stretch is like: how often it gets along it, and past a hunter on it.
    stretches: HashMap<u32, (f32, f32)>,
    /// What the ways on from the end of a leg, there at a moment, are worth, and the best of them
    /// with when it's at its end.
    ways: HashMap<(usize, u32), Beyond>,
}

impl Open<'_> {
    /// Whether a hunter comes at it on `leg`, on it from `start` (s), or already so many m along.
    fn meets(&self, leg: Leg, start: f32, on_it: Option<f32>) -> bool {
        let length = self.board.length(leg);
        (self.met.iter()).any(|&(on, speed)| {
            let (there, speed) = if leg.forward {
                (on.s, speed)
            } else {
                (length - on.s, -speed)
            };
            let own = on_it.unwrap_or(0.0);
            // (Gone from it by then: what it does at the junction counts.)
            let gone = on_it.is_none() && speed < -COMES && there / -speed < start;
            on.stretch == leg.stretch
                && speed < COMES
                && there > own
                && !gone
                && (start < MEETS || on_it.is_some())
        })
    }

    /// What going along `leg` (from another, or it's on it so many m along) is worth, being on
    /// it from `start` to `end` (s), a hunter
    /// `behind` it (s) as it comes to it.
    fn along(
        &mut self,
        (from, leg): (Result<Leg, f32>, Leg),
        (start, end): (f32, f32),
        behind: f32,
    ) -> f32 {
        let net = &*self.board.ground.net;
        let hand = self.danger[net.graph.end(leg) as usize] - end;
        let (pace, board, tag) = (self.pace, self.board, self.tag);
        let (passable, past) = *self.stretches.entry(leg.stretch).or_insert_with(|| {
            let s = board.length(leg) / 2.0;
            let wide = net.width(OnRoad {
                stretch: leg.stretch,
                s,
            });
            let past = match (tag, wide >= PASSES) {
                (false, _) => PAST_ANY,
                (true, true) => PAST,
                (true, false) => PAST / 10.0,
            };
            (1.0 - net.hardship(leg, pace.turns.tightest), past)
        });
        // (Only as it goes in: in there already, farther in is no worse.)
        let country = |leg: Leg| {
            if board.ground.leads_on[leg.stretch as usize] {
                (board.ground.behind(leg) / COUNTRY).clamp(POCKET, 1.0)
            } else {
                NOWHERE
            }
        };
        let open = (country(leg) / country(from.unwrap_or(leg))).min(1.0);
        let through = maths::exp(sure(hand) - sure(behind)).clamp(past, 1.0);
        let through = if self.meets(leg, start, from.err()) {
            through.min(past)
        } else {
            through
        };
        let far = 1.0 - maths::exp(-hand.max(0.0) / FAR_OFF);
        let time = end.min(AHEAD) - start;
        let road = time
            * maths::exp(-end.min(AHEAD) / SOONER)
            * (0.2 + 0.8 * far)
            * board.likes_part(self.seed, leg, behind);
        let beyond = if end < AHEAD {
            self.beyond(leg, end).0
        } else {
            0.0
        };
        through * open * passable * (road + beyond)
    }

    /// How long the turn from `leg` into `next` takes (s), and how well it gets round.
    fn turn(&self, leg: Leg, next: Leg) -> (f32, f32) {
        let (net, pace) = (&*self.board.ground.net, self.pace);
        let takes = pace.turn_time(net, leg, next);
        if next == super::net::back(leg) {
            return (takes, 1.0);
        }
        if self.tight.contains(&(leg, next)) {
            return (takes.max(net.turning_round(leg)), SHUNTS);
        }
        let turns = &pace.turns;
        let radius = net.turn_radius(leg, next, turns.half_width) * turns.tightest;
        let eased = ((radius - TIGHT) / (EASY - TIGHT)).clamp(0.0, 1.0);
        (takes, SHUNTS + (1.0 - SHUNTS) * eased)
    }

    /// What the ways on from the end of `leg` are worth, there at `time` (s), and the best.
    fn beyond(&mut self, leg: Leg, time: f32) -> Beyond {
        let key = (order(leg), (time / MOMENT) as u32);
        if let Some(&known) = self.ways.get(&key) {
            return known;
        }
        let net = &*self.board.ground.net;
        let behind = self.danger[net.graph.end(leg) as usize] - time;
        let (mut best, mut most, mut all) = ((0.0, None), 0.0f32, 0.0);
        for next in net.onwards(leg).chain([super::net::back(leg)]) {
            // (Each takes a while, or there'd be no end to them.)
            let (takes, eased) = self.turn(leg, next);
            let eased = 1.0 - (1.0 - eased) * maths::exp(-(behind - SPARE.0).max(0.0) / SPARE.1);
            let start = time + takes.max(0.05);
            let end = start + self.pace.part(net, next, self.board.length(next));
            if start > AHEAD {
                continue;
            }
            let mut worth = eased * self.along((Ok(leg), next), (start, end), behind);
            if next == super::net::back(leg) {
                worth *= round(behind, takes);
            }
            all += worth;
            most = worth.max(most);
            let kept = if self.before.windows(2).any(|pair| pair == [leg, next]) {
                KEPT * worth
            } else {
                worth
            };
            let liked = kept * self.board.likes_turn(self.seed, leg, next, behind);
            if liked > best.0 {
                best = (liked, Some((next, end)));
            }
        }
        // (By how long it's been on its way since the last: ten junctions in a village's street aren't
        // ten times the choice.)
        let others = OTHERS * (self.board.length(leg) / BLOCK).min(1.0);
        let known = (most + others * (all - most).min(most), best.1);
        self.ways.insert(key, known);
        known
    }
}

#[cfg(test)]
impl Open<'_> {
    /// Prints what it reckons with along the best way from `leg` on.
    fn why(&mut self, mut leg: Leg, mut end: f32) {
        let net = &*self.board.ground.net;
        let mut line = String::new();
        for _ in 0..12 {
            let hand = self.danger[net.graph.end(leg) as usize] - end;
            let (worth, next) = self.beyond(leg, end);
            let known = self
                .stretches
                .get(&leg.stretch)
                .map_or(0.0, |known| known.0);
            line += &format!(
                " {}{} to {end:.0} hand {hand:.0} ({known:.2}) then {worth:.1};",
                leg.stretch,
                if leg.forward { "+" } else { "-" },
            );
            let Some(next) = next else {
                break;
            };
            (leg, end) = next;
        }
        println!("WHY  {line}");
    }
}

impl Board {
    /// How much the round's chance has it like going from `leg` into `next` (up to 1), a hunter
    /// `behind` it (s) there.
    fn likes_turn(&self, seed: u64, leg: Leg, next: Leg, behind: f32) -> f32 {
        let least = PICKS + (NEARLY - PICKS) * hurried(behind);
        let turn = (order(leg) as u64) << 32 | order(next) as u64;
        least + (1.0 - least) * super::luck(seed, turn)
    }

    /// How much it likes the part of the map `leg` is in (up to 1), a hunter `behind` it (s) there.
    fn likes_part(&self, seed: u64, leg: Leg, behind: f32) -> f32 {
        let stretch = &self.ground.net.graph.stretches[leg.stretch as usize];
        let part = (stretch.points[stretch.points.len() / 2] / PART)
            .floor()
            .as_ivec2();
        let part = u64::from(part.x as u32) << 32 | u64::from(part.y as u32);
        let least = LIKED + (NEARLY - LIKED) * hurried(behind);
        least + (1.0 - least) * super::luck(seed, !part)
    }

    /// The way the hunted AI car takes (or a clean one in Infected), `since` the head start's end (s), from hunters who're
    /// everywhere as soon as `hunters` says (`tag`: a touch is enough).
    pub(super) fn escape(
        &self,
        (seen, pace, at): (&Seen, &Pace, &Placed),
        hunters: &[(&Reach, &Pace, Met)],
        since: f32,
        tag: bool,
    ) -> Option<Plan> {
        let net = &*self.ground.net;
        let reaches: Vec<&Reach> = hunters.iter().map(|(reach, ..)| *reach).collect();
        // (Until the head start's over they stand.)
        let held = (-since).max(0.0);
        let before: &[Leg] = match self.plans.get(&seen.id) {
            Some(Plan::Escape { legs, .. }) => legs,
            _ => &[],
        };
        let own = self.own.get(&seen.id);
        // (Clean ones are several: each its own way.)
        let seed = if self.chosen() {
            self.seed
        } else {
            self.seed ^ u64::from(seen.id).rotate_left(32)
        };
        let mut open = Open {
            board: self,
            pace,
            danger: self
                .danger(&reaches)
                .iter()
                .map(|time| time + held)
                .collect(),
            tag,
            seed,
            tight: own.map_or(&[], |own| &own.tight),
            met: hunters.iter().map(|&(.., met)| met).collect(),
            before,
            stretches: HashMap::default(),
            ways: HashMap::default(),
        };
        let near = (hunters.iter())
            .map(|(reach, pace, _)| reach.at(net, pace, at.on) + held)
            .fold(f32::INFINITY, f32::min);
        let mut best: Option<(f32, Leg, f32)> = None;
        let (car, speed) = (seen.car.at, seen.car.velocity.length());
        let by_its_way = own.and_then(|own| own.on).filter(|&(leg, s)| {
            let on = OnRoad {
                stretch: leg.stretch,
                s,
            };
            !net.wrong_way(leg) && net.point(on).distance(car) < OFF_ITS_WAY
        });
        let begins = by_its_way.map_or_else(|| at.begins.clone(), |on| begins_on(net, speed, on));
        for &(leg, s, time) in &begins {
            let length = self.length(leg);
            let rest = if leg.forward { length - s } else { s };
            let end = time + pace.part(net, leg, rest);
            let own = if leg.forward { s } else { length - s };
            let worth = round(near, time) * open.along((Err(own), leg), (time, end), near);
            let worth = if before.contains(&leg) {
                KEPT * worth
            } else {
                worth
            } * self.likes_turn(seed, leg, leg, near);
            if best.is_none_or(|(most, ..)| worth > most) {
                best = Some((worth, leg, end));
            }
        }
        #[cfg(test)]
        if std::env::var("HUNT_WHY").is_ok() {
            println!("WHY {:.1} s, hunter {near:.1} s off:", self.time);
            for &(leg, s, time) in &begins {
                let rest = if leg.forward { self.length(leg) - s } else { s };
                open.why(leg, time + pace.part(net, leg, rest));
            }
        }
        let (_, mut leg, mut end) = best?;
        let mut way = vec![leg];
        while end < LONG
            && let (_, Some(next)) = open.beyond(leg, end)
            // (No leg twice: a driver told of a new way looks for the one it's on in it.)
            && !way.contains(&next.0)
        {
            (leg, end) = next;
            way.push(leg);
        }
        let was = matches!(
            self.plans.get(&seen.id),
            Some(Plan::Escape { calm: true, .. })
        );
        let calm = near > if was { CALM.1 } else { CALM.0 };
        Some(Plan::Escape { legs: way, calm })
    }
}

/// Whether a hunter `behind` it (s) leaves it no pick (1) or all of it (0; `UNHURRIED`).
fn hurried(behind: f32) -> f32 {
    ((UNHURRIED.1 - behind) / (UNHURRIED.1 - UNHURRIED.0)).clamp(0.0, 1.0)
}

fn order(leg: Leg) -> usize {
    2 * leg.stretch as usize + usize::from(leg.forward)
}

/// Slower than this (m/s) with a hunter within so far (m, between them) it has to get out, once
/// that's so for this long (s); by slow moves only standing counts, for this long.
const SLOW: f32 = 2.5;
const ABOUT: f32 = 7.0;
const STOPPED: f32 = 0.35;
const STANDS: f32 = 0.5;
const MOVES_STOPPED: f32 = 1.5;
/// It's out again this fast (m/s), or with nobody within so far (m).
const OUT: f32 = 6.0;
const CLEAR: f32 = 12.0;
/// The ways out it looks at: arcs of so much of its lock, looked along every so far (m), as far as
/// this (m).
const LOCKS: [f32; 5] = [0.0, 0.5, -0.5, 1.0, -1.0];
const EVERY: f32 = 0.5;
const REACH: f32 = 12.0;
/// Changing between forwards and back costs it so much (m), going on as it does is worth so much.
const CHANGE: f32 = 1.5;
const GOES_ON: f32 = 1.0;
/// It goes one way for so long at most (s), till it stands so long there (s); the answer's taken up
/// after so many steps.
const GOES: f32 = 2.5;
const STANDS_THERE: f32 = 0.5;
const TAKES: u64 = 6;
/// Up to this steep (m a metre).
const STEEP: f32 = 0.3;

/// A way out of a box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Out {
    pub back: bool,
    /// Of its lock (as `DriverInput::steer`).
    pub lock: f32,
    /// How far there's room (m).
    pub room: f32,
}

/// Getting out of a box.
#[derive(Default)]
pub(super) struct Boxed {
    slow: f32,
    out: Option<Out>,
    /// For how long it's gone that way, and stood doing so (s).
    goes: f32,
    stands: f32,
    asked: Option<(u64, Work<Option<Out>>)>,
    since_shift: f32,
}

impl Boxed {
    /// Whether it's getting out.
    #[cfg(test)]
    pub fn at_it(&self) -> bool {
        self.out.is_some()
    }
}

/// How far a car of `shape` gets from `pose` along an arc of `lock` until it touches something, one
/// of the `others` or comes to where it can't drive (m).
fn room(net: &Net, (pose, shape): (&Pose, &Shape), back: bool, lock: f32, others: &[Other]) -> f32 {
    let sign = if back { -1.0 } else { 1.0 };
    let bend = lock / shape.radius;
    let (mut rear, mut forward, mut height) = (pose.rear, pose.forward, pose.height);
    let began: Vec<f32> = (others.iter())
        .map(|other| between((rear, forward), shape, other))
        .collect();
    let mut gone = 0.0;
    while gone < REACH {
        // (Leftwards forwards; back the tail goes to the left.)
        let turn = bend * EVERY * sign;
        forward = turned(forward, turn);
        rear += forward * sign * EVERY;
        gone += EVERY;
        let middle = rear + forward * shape.ahead;
        let ground = net.terrain.ground(middle.x, middle.y, height + 0.5);
        if (ground.height - height).abs() > STEEP * EVERY + 0.1 || !drivable(ground.surface) {
            return gone - EVERY;
        }
        height = ground.height;
        if touches(net, shape, (rear, forward), height + 0.5) {
            return gone - EVERY;
        }
        // (One it touches already it may leave.)
        let hits = others.iter().zip(&began).any(|(other, began)| {
            let gap = between((rear, forward), shape, other);
            gap < 0.05 && gap < began - 0.02
        });
        if hits {
            return gone - EVERY;
        }
    }
    gone
}

/// `way` turned to the left by `angle` (rad), as the map's x and z are seen from above.
pub(super) fn turned(way: Vec2, angle: f32) -> Vec2 {
    let (sin, cos) = (maths::sin(angle), maths::cos(angle));
    Vec2::new(way.x * cos + way.y * sin, way.y * cos - way.x * sin)
}

/// The way out with the most room, going on as it does (`now`) for preference and towards where its
/// way goes (`to`).
fn way_out(
    net: &Net,
    car: (&Pose, &Shape),
    others: &[Other],
    now: Option<Out>,
    to: Option<Vec2>,
) -> Option<Out> {
    let mut best: Option<(f32, Out)> = None;
    for back in [false, true] {
        for lock in LOCKS {
            let room = room(net, car, back, lock, others);
            let mut worth = room;
            if let Some(now) = now {
                worth -= if now.back != back { CHANGE } else { 0.0 };
                worth += if (now.back, now.lock) == (back, lock) {
                    GOES_ON
                } else {
                    0.0
                };
            }
            if let Some(to) = to {
                let sign = if back { -1.0 } else { 1.0 };
                worth += 1.5 * sign * car.0.forward.dot(to);
            }
            if best.is_none_or(|(most, _)| worth > most) {
                best = Some((worth, Out { back, lock, room }));
            }
        }
    }
    best.map(|(_, out)| out)
}

impl Player {
    /// The hunted's part, after the driver's: calmly with nobody near, and out of a box.
    /// (`held`: in the head start they only stand about it.)
    pub(super) fn gets_away(
        &mut self,
        car: &Car,
        desk: &Desk,
        held: bool,
        input: &mut DriverInput,
    ) {
        if let Some(Plan::Escape { calm: true, .. }) = self.plan()
            && car.forward_speed() > CALMLY
        {
            input.throttle = 0.0;
        }
        if !held {
            self.break_out(car, desk, input);
        }
    }

    /// Stopped with hunters about it: `input` goes where there's room.
    pub(super) fn break_out(&mut self, car: &Car, desk: &Desk, input: &mut DriverInput) {
        let (pose, shape) = (
            Pose::of(car),
            Shape::of(&car.setup, super::roam::wet_of(car)),
        );
        let nearest = (self.others.iter())
            .map(|other| between((pose.rear, pose.forward), &shape, other))
            .fold(f32::INFINITY, f32::min);
        let speed = car.forward_speed();
        let (slow, stopped) = if self.roam.moves() {
            (STANDS, MOVES_STOPPED)
        } else {
            (SLOW, STOPPED)
        };
        let boxed = &mut self.boxed;
        boxed.since_shift += STEP;
        if car.hold > 0.0 || !car.drivetrain.running {
            (boxed.out, boxed.asked, boxed.slow) = (None, None, 0.0);
            return;
        }
        boxed.slow = if speed.abs() < slow && nearest < ABOUT {
            boxed.slow + STEP
        } else {
            0.0
        };
        if boxed.out.is_some_and(|out| !out.back && speed > OUT) || nearest > CLEAR {
            (boxed.out, boxed.asked) = (None, None);
        }
        let step = self.step;
        let done = boxed.goes > GOES || boxed.stands > STANDS_THERE;
        let wants = match boxed.out {
            None => boxed.slow > stopped,
            Some(_) => done,
        };
        if wants && boxed.asked.is_none() {
            let mut others = self.others.clone();
            others.extend(self.traffic.iter().map(|there| there.car));
            let net = self.roam.net().clone();
            // (Blocked where it was going, that's not the way.)
            let now = boxed.out.filter(|_| boxed.stands <= STANDS_THERE);
            let to = self.roam.on().map(|(leg, s)| net.way(leg, s));
            boxed.asked = Some((
                step + TAKES,
                desk.give(move || way_out(&net, (&pose, &shape), &others, now, to)),
            ));
        }
        if let Some((due, work)) = &mut boxed.asked
            && step >= *due
        {
            match work.take() {
                Ok(out) => {
                    boxed.out = *out;
                    (boxed.goes, boxed.stands) = (0.0, 0.0);
                    boxed.asked = None;
                }
                Err(super::roam::Not::Yet) => {}
                Err(super::roam::Not::Ever) => boxed.asked = None,
            }
        }
        let Some(out) = boxed.out else {
            return;
        };
        boxed.goes += STEP;
        let mut push = DriverInput {
            steer: out.lock,
            traction_control: true,
            abs: true,
            ..DriverInput::for_car(car)
        };
        let gear = car.drivetrain.selected_gear();
        if (gear < 0) != out.back || gear == 0 {
            if speed.abs() < super::REVERSE_SPEED_SHIFT {
                if boxed.since_shift >= SHIFT_AGAIN {
                    let engine = &car.setup.engine;
                    let presses = if out.back {
                        car.drivetrain.presses_to(engine, -1)
                    } else {
                        car.drivetrain.presses_to_race(engine)
                    };
                    push = push.shifting(presses);
                    boxed.since_shift = 0.0;
                }
            } else {
                push.brake = 1.0;
            }
            *input = push;
            return;
        }
        boxed.stands = if speed.abs() < 0.3 {
            boxed.stands + STEP
        } else {
            0.0
        };
        push.throttle = 1.0;
        *input = push;
    }
}

/// How far apart (m; below 0 they touch) a car standing so (its rear axle's middle, the way it
/// faces) and another are.
fn between((rear, forward): (Vec2, Vec2), shape: &Shape, other: &Other) -> f32 {
    let pose = Pose {
        rear,
        forward,
        height: 0.0,
    };
    super::hunt::between(&pose, shape, other)
}

#[cfg(test)]
pub(super) mod tests;
