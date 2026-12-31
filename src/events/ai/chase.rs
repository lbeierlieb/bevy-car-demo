//! What AI cars after each other know and do, whatever the game (`Rule`): Infected (`infected`) and
//! the car hunt (`hunt`). Where each goes, all by `roam::Driver` (`Want`), and a chaser's last metres
//! into the car it's after (`Player::attack`, `Player::ram`).
//!
//! One `Mind` per round thinks for all its AI cars at once, every `THINK` steps: it knows where
//! every car is and which are chasers (as the players see it on the map), never who will be. What it
//! works out (`Board::think`: the game's) is done at the round's `Desk` and taken up `TAKES` steps
//! later, so nothing heavy is in a step; each car takes its new `Plan` up in a step of its own.
//!
//! What it reckons with is time on the roads: how soon each car is everywhere (`net::Reach`, by its
//! own `Pace`).
//!
//! - A way to flee (`Board::flight`) is safe as far as the car is at each junction before any chaser
//!   can be. It takes the safe way with the most time in hand that ends where there are several
//!   ways on, never into a dead end if there's another.
//! - The last metres where a touch counts: a short look ahead (`attack`); so a hit or a push to stop somebody.
//! - Holding one that's been stopped: `hold`.
//! - The last metres into a car that stands (`Player::ram`): straight at where the other car will be, a little faster than
//!   it (`TAG`), so the touch doesn't wreck either; off the road too, but not farther than
//!   `OFF_ROAD`.
//! - Standing in traffic's way, it goes on to stand where there's a lane beside it
//!   (`Player::out_of_the_way`).

use std::sync::{Arc, Mutex};

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::attack::{Able, Aim, Attack};
use super::dodge::Dodge;
use super::front;
use super::hold::Hold;
use super::hunt::Station;
use super::hunted::Boxed;
use super::manoeuvre::{Pose, Shape, touches};
use super::net::{Begin, Net, Pace, Reach, Turn, back};
use super::roam::{self, Desk, Not, Want, Work, wet_of};
use super::traffic::Vehicle;
use super::verge::{drivable, laid};
use super::{Other, SEE, STEP, Sense, Turns};
use crate::car::{Car, CarSetup, DriverInput};
use crate::net::protocol::PlayerId;
use crate::physics::collision::Obstacles;
use crate::road_graph::{Leg, OnRoad};
use crate::terrain::Terrain;

/// It thinks this often, what it works out is taken up so many steps after, and each car looks for
/// its plan every so many steps, one after the other.
const THINK: u64 = 48;
const TAKES: u64 = 18;
const LOOKS: u64 = 12;
/// The time in hand that's as good as any (s), and how soon nobody's there that's as good as
/// any.
pub(super) const IN_HAND: f32 = 8.0;
pub(super) const LONG: f32 = 60.0;
/// A way is safe with so much in hand at each junction (s).
const SAFE: f32 = 0.8;
/// How far ahead a flight is looked at (s).
const AHEAD: f32 = 45.0;
/// What a place is worth (s): each second until someone's there, each way on (two at most), being
/// in a dead end, being near where another one that flees goes (within `CROWDED`, m), and what it goes
/// for already.
pub(super) const FAR: f32 = 0.25;
pub(super) const WAY_ON: f32 = 2.0;
pub(super) const DEAD_END: f32 = -20.0;
const CROWD: f32 = -4.0;
const CROWDED: f32 = 150.0;
const KEPT: f32 = 4.0;
/// By the round's chance it's worth up to so much more (s): of places nearly as good as the best another is
/// gone to in another round.
pub(super) const LIKED: f32 = 4.0;
/// It stands so far short of a junction (m).
const SHORT_OF: f32 = 12.0;

/// A chaser reckons with where another car is in up to so long (s), looked at every second.
pub(super) const FORESEEN: usize = 24;
/// Being late counts so much more than the time itself.
pub(super) const LATE: f32 = 1.5;

/// Off the road by more than this past its edge (m) a car is somewhere else.
const OFF: f32 = 2.0;
/// Over open ground it's reckoned to go this fast (m/s).
pub(super) const OPEN: f32 = 4.0;
/// A standing car takes this much longer than one at speed (s), over so much (m/s).
const PULLS_AWAY: f32 = 1.5;
pub(super) const AT_SPEED: f32 = 12.0;

/// The last metres: from this near (m, between them) or as far as it takes to slow down for
/// it, at so much more than the other car's speed (m/s), slowing down for that so hard (m/s²).
const NEAR: f32 = 9.0;
const TAG: f32 = 4.5;
pub(super) const SLOWS: f32 = 5.0;
/// Slower than this (m/s) a car stands.
pub(super) const STANDS: f32 = 2.0;
/// Coming at each other it goes no faster than this (m/s).
const HEAD_ON: f32 = 4.0;
/// It aims where the other is this long on at most (s).
const LEAD: f32 = 0.8;
/// Off the road for no more than this (m), up banks no steeper than this (m a metre).
pub(super) const OFF_ROAD: f32 = 10.0;
pub(super) const BANK: f32 = 0.3;
/// Having got nowhere by it for so long (s) it leaves it for so long (s).
const NOWHERE: f32 = 1.5;
const LEAVES: f32 = 4.0;
/// Slow moves are finished before it looks for a new plan, for so long at most (s).
const FINISHES: f32 = 12.0;

/// The ground AI cars play on, made as the events come on the map.
#[derive(Clone)]
pub struct Ground {
    pub net: Arc<Net>,
    /// The stretches that don't end in a dead end (`Net::leading_on`).
    pub(super) leads_on: Arc<Vec<bool>>,
    /// How much road is behind each leg with no other way back (`Net::pockets`).
    pockets: Arc<Vec<f32>>,
    /// How much road the smallest pocket has that each stretch is in (m; infinite: in none).
    pub(super) enclosed: Arc<Vec<f32>>,
}

impl Ground {
    /// The roads of `terrain` inside the area, whose fence stands there.
    pub fn new(
        terrain: &Terrain,
        fence: Arc<Obstacles>,
        area: &crate::events::infected::Area,
    ) -> Self {
        Self::of(Arc::new(Net::new(
            terrain,
            fence,
            Some(&|p| area.contains(p)),
        )))
    }

    /// All the roads of `terrain` (seconds of work: off the server's thread).
    pub fn whole(terrain: &Terrain) -> Self {
        Self::of(Arc::new(Net::new(terrain, Default::default(), None)))
    }

    /// Whether the road at `at` goes on the way `way`: not into a dead end, nor a pocket of the map
    /// with one way in.
    pub fn leads(&self, at: Vec2, way: Vec2) -> bool {
        const NEAR: f32 = 4.0;
        const ALONG: f32 = 0.7;
        let net = &*self.net;
        let along = |beside: &super::net::Beside| {
            net.graph.stretches[beside.on.stretch as usize]
                .way(beside.on.s)
                .dot(way)
        };
        (net.near(at, NEAR).into_iter())
            .filter(|beside| along(beside).abs() > ALONG)
            .min_by(|a, b| a.off.total_cmp(&b.off))
            .is_some_and(|beside| {
                let leg = Leg {
                    stretch: beside.on.stretch,
                    forward: along(&beside) > 0.0,
                };
                net.core(leg.stretch)
                    && !net.wrong_way(leg)
                    && self.leads_on[leg.stretch as usize]
                    && self.behind(leg) > super::hunted::COUNTRY
            })
    }

    pub(super) fn of(net: Arc<Net>) -> Self {
        let leads_on = net.leading_on();
        let pockets = net.pockets(&leads_on);
        let small = |behind: f32| behind < super::hunted::COUNTRY;
        Self {
            enclosed: Arc::new(net.enclosed(&leads_on, &pockets, small)),
            pockets: Arc::new(pockets),
            leads_on: Arc::new(leads_on),
            net,
        }
    }

    /// How much road is behind the end of `leg` with no other way back than along it (m).
    pub(super) fn behind(&self, leg: Leg) -> f32 {
        self.pockets[super::net::leg_index(leg)]
    }
}

/// A car of the round as the server has it now.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub id: PlayerId,
    /// After the others (Infected: infected; the hunt: a hunter), not to be caught.
    pub chases: bool,
    pub ai: bool,
    pub car: Other,
    pub height: f32,
}

/// What an AI car is to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Go and stand there.
    Stand(Vec2),
    /// Along these legs.
    Flee(Vec<Leg>),
    /// The hunted, or a clean one, along these legs, `calm` with nobody near.
    Escape { legs: Vec<Leg>, calm: bool },
    /// After this car, by way of there (standing there, it's to be come to and touched).
    Chase { whom: PlayerId, by: Vec2 },
    /// The same, and once it's near it to its station about it, to stop it.
    Press {
        whom: PlayerId,
        by: Vec2,
        station: Station,
    },
}

/// Which game it is, with what its AI cars go by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    /// The first is infected so long after the start (s).
    Infected { spread: f32 },
    /// The hunt, won by a touch too or only by stopping the hunted; the hunters are held for so
    /// long (s).
    Hunt { tag: bool, head_start: f32 },
}

pub(super) type Plans = HashMap<PlayerId, Plan>;

/// A car's pace, or its making.
enum Known {
    /// (As one that flees, and as one that's after somebody.)
    Made([Arc<Pace>; 2]),
    Coming(Work<Pace>),
}

/// What a round's AI cars know and think, all together.
pub struct Mind {
    ground: Ground,
    desk: Desk,
    skill: f32,
    rule: Rule,
    /// What the round's chances are drawn by (`luck`).
    seed: u64,
    step: u64,
    pub(super) seen: Vec<Seen>,
    paces: HashMap<PlayerId, Known>,
    plans: Plans,
    work: Option<(u64, Work<Plans>)>,
    /// What the AI cars that get away know of their ways themselves.
    own: HashMap<PlayerId, Own>,
    /// The legs traffic blocks for each AI car now, and how much longer they take (s).
    shut: Vec<(PlayerId, Leg, f32)>,
    /// The hunted flees as Infected's clean cars do (`Board::flight`).
    #[cfg(test)]
    pub simple: bool,
}

/// A round's mind, shared by its cars.
pub type Shared = Arc<Mutex<Mind>>;

impl Mind {
    /// For a round on `ground`, its chances drawn by `seed`: with another one the cars go other ways.
    pub fn new(ground: Ground, desk: Desk, rule: Rule, seed: u64) -> Self {
        Self {
            ground,
            desk,
            skill: 1.0,
            rule,
            seed,
            step: 0,
            seen: Vec::new(),
            paces: HashMap::default(),
            plans: Plans::default(),
            work: None,
            own: HashMap::default(),
            shut: Vec::new(),
            #[cfg(test)]
            simple: false,
        }
    }

    pub fn ground(&self) -> &Ground {
        &self.ground
    }

    /// Before each step: the cars as they are (`setup` and how wet the roads are for each, looked
    /// at once).
    pub fn see<'a>(&mut self, cars: impl Iterator<Item = (Seen, &'a CarSetup, f32)>) {
        self.step += 1;
        self.seen.clear();
        for (seen, setup, wet) in cars {
            self.seen.push(seen);
            let known = self.paces.entry(seen.id).or_insert_with(|| {
                let (net, setup, skill) = (self.ground.net.clone(), setup.clone(), self.skill);
                Known::Coming(self.desk.give(move || Pace::new(&net, &setup, skill, wet)))
            });
            if let Known::Coming(work) = known {
                match work.take() {
                    Ok(pace) => {
                        let after = pace.after();
                        *known = Known::Made([Arc::new(*pace), Arc::new(after)]);
                    }
                    Err(Not::Yet) => {}
                    Err(Not::Ever) => {
                        self.paces.remove(&seen.id);
                    }
                }
            }
        }
        if let Some((due, work)) = &mut self.work
            && self.step >= *due
        {
            match work.take() {
                Ok(plans) => {
                    self.plans = *plans;
                    self.work = None;
                }
                Err(Not::Yet) => {}
                Err(Not::Ever) => self.work = None,
            }
        }
        if self.work.is_none() && self.step.is_multiple_of(THINK) {
            let cars = (self.seen.iter())
                .filter_map(|seen| match self.paces.get(&seen.id)? {
                    Known::Made(paces) => {
                        let pace = &paces[usize::from(seen.chases)];
                        let shut = || (self.shut.iter()).filter(|(id, ..)| *id == seen.id);
                        let pace = match shut().next() {
                            Some(_) => {
                                Arc::new(pace.without(shut().map(|(_, leg, more)| (*leg, *more))))
                            }
                            None => pace.clone(),
                        };
                        Some((*seen, pace))
                    }
                    Known::Coming(_) => None,
                })
                .collect();
            let board = Board {
                ground: self.ground.clone(),
                cars,
                plans: self.plans.clone(),
                rule: self.rule,
                seed: self.seed,
                time: self.step as f32 * STEP,
                own: self.own.clone(),
                #[cfg(test)]
                simple: self.simple,
            };
            self.work = Some((self.step + TAKES, self.desk.give(move || board.think())));
        }
    }

    /// What `id` is to do, as far as that's known.
    pub fn plan(&self, id: PlayerId) -> Option<&Plan> {
        self.plans.get(&id)
    }
}

/// The round as it's thought about: every car and its pace, and what the AI cars do so far.
pub(super) struct Board {
    pub ground: Ground,
    pub cars: Vec<(Seen, Arc<Pace>)>,
    pub plans: Plans,
    rule: Rule,
    pub seed: u64,
    /// Since the round began (s).
    pub time: f32,
    pub own: HashMap<PlayerId, Own>,
    #[cfg(test)]
    pub simple: bool,
}

/// What an AI car that gets away knows of its way itself.
#[derive(Clone, Default)]
pub(super) struct Own {
    /// The turns it found too tight for it.
    pub tight: Vec<Turn>,
    /// The leg it's on and how far along (in a junction the nearest road may be another).
    pub on: Option<(Leg, f32)>,
}

/// Where a car is, on the roads.
pub(super) struct Placed {
    pub begins: Vec<Begin>,
    pub on: OnRoad,
    /// How far off its road's edge (m).
    pub off: f32,
}

/// A way to flee: its legs, how far along its first it begins (m), and what it's worth (s).
pub(super) struct Flight {
    pub legs: Vec<Leg>,
    pub begin: Begin,
    pub worth: f32,
}

impl Board {
    fn think(&self) -> Plans {
        match self.rule {
            Rule::Infected { spread } => self.infected(spread - self.time),
            Rule::Hunt { tag, head_start } => self.hunt(tag, self.time - head_start),
        }
    }

    /// Where each car is on the roads.
    pub(super) fn places(&self) -> Vec<Option<Placed>> {
        (self.cars.iter())
            .map(|(seen, _)| placed(&self.ground.net, seen))
            .collect()
    }

    /// Whether one is hunted (else those that flee are several).
    pub(super) fn chosen(&self) -> bool {
        matches!(self.rule, Rule::Hunt { .. })
    }

    /// Where a car is on the roads, and how fast it goes along them.
    pub(super) fn along(&self, seen: &Seen, placed: &Placed) -> super::hunted::Met {
        let along = Leg {
            stretch: placed.on.stretch,
            forward: true,
        };
        let way = self.ground.net.way(along, placed.on.s);
        (placed.on, seen.car.velocity.dot(way))
    }

    pub(super) fn end(&self, leg: Leg) -> Vec2 {
        let length = self.length(leg);
        self.ground.net.point(OnRoad {
            stretch: leg.stretch,
            s: if leg.forward { length } else { 0.0 },
        })
    }

    pub(super) fn length(&self, leg: Leg) -> f32 {
        self.ground.net.graph.stretches[leg.stretch as usize].length()
    }

    /// A little short of the end of `leg`.
    pub(super) fn short_of(&self, leg: Leg) -> Vec2 {
        let length = self.length(leg);
        let short = SHORT_OF.min(length / 2.0);
        self.ground.net.point(OnRoad {
            stretch: leg.stretch,
            s: if leg.forward { length - short } else { short },
        })
    }

    /// Where a car stops that goes on standing: where it is, or where it comes to a stand on its
    /// road.
    pub(super) fn pulls_up(&self, seen: &Seen, at: &Placed) -> Vec2 {
        let speed = seen.car.velocity.length();
        if speed < 1.0 {
            return seen.car.at;
        }
        let (leg, s, _) = at.begins[0];
        let on = speed * speed / (2.0 * SLOWS) + 2.0 * speed * STEP * TAKES as f32 + 5.0;
        let s = if leg.forward { s + on } else { s - on };
        self.ground.net.point(OnRoad {
            stretch: leg.stretch,
            s: s.clamp(0.0, self.length(leg)),
        })
    }

    /// How soon any of the chasers can be at each junction (s).
    pub(super) fn danger(&self, chasers: &[&Reach]) -> Vec<f32> {
        let graph = &self.ground.net.graph;
        let mut danger = vec![f32::INFINITY; graph.nodes.len()];
        for reach in chasers {
            for (leg, time) in reach.ends() {
                let node = &mut danger[graph.end(leg) as usize];
                *node = node.min(time);
            }
        }
        danger
    }

    /// What it costs to be on a stretch in a pocket of the map with one way in (s; less than nothing).
    pub(super) fn shut_in(&self, stretch: u32) -> f32 {
        let road = self.ground.enclosed[stretch as usize];
        DEAD_END / 2.0 * (1.0 - road / super::hunted::COUNTRY).max(0.0)
    }

    /// What the ways on from the end of `leg` are worth (s).
    pub(super) fn ways_on(&self, leg: Leg) -> f32 {
        let (net, leads_on) = (&*self.ground.net, &*self.ground.leads_on);
        let on = (net.onwards(leg))
            .filter(|next| leads_on[next.stretch as usize] && !net.wrong_way(*next))
            .count();
        // (The junction before a pocket isn't in it.)
        let shut_in = (net.onwards(leg).chain([leg]))
            .map(|leg| self.shut_in(leg.stretch))
            .fold(f32::NEG_INFINITY, f32::max);
        match on {
            0 => DEAD_END,
            on => WAY_ON * (on.min(3) - 1) as f32 + shut_in,
        }
    }

    pub(super) fn crowd(&self, at: Vec2, others: &[Vec2]) -> f32 {
        let near = |other: &&Vec2| other.distance(at) < CROWDED;
        CROWD * others.iter().filter(near).count() as f32
    }

    /// How much the round's chance has the end of `leg` liked (0 to 1).
    pub(super) fn liking(&self, leg: Leg) -> f32 {
        super::luck(self.seed, u64::from(self.ground.net.graph.end(leg)))
    }

    /// The best way away from where the `danger` is, being elsewhere than the `others` go, its end
    /// worth up to `liked` more by chance (`LIKED`: its own way; 0: what others can expect of it).
    pub(super) fn flight(
        &self,
        seen: &Seen,
        pace: &Pace,
        at: &Placed,
        danger: &[f32],
        others: &[Vec2],
        liked: f32,
    ) -> Option<Flight> {
        let net = &*self.ground.net;
        let graph = &net.graph;
        let before = match self.plans.get(&seen.id) {
            Some(Plan::Flee(legs)) => legs.as_slice(),
            _ => &[],
        };
        let hand = |leg: Leg, time: f32| danger[graph.end(leg) as usize] - time;
        let ways = Reach::new(net, pace, at.begins.clone(), |leg, time| {
            time < AHEAD && hand(leg, time) > SAFE
        });
        let mut best: Option<(f32, Flight)> = None;
        for (leg, time) in ways.ends() {
            let legs = ways.way(leg);
            let least = (legs.iter())
                .map(|&leg| hand(leg, ways.end(leg)))
                .fold(IN_HAND, f32::min);
            // (Of the way it's on already: where it goes on from the road it's on now.)
            let kept = (before.iter().position(|l| *l == legs[0]))
                .is_some_and(|k| legs.len() > 1 && before.get(k + 1) == legs.get(1));
            let worth = least
                + FAR * danger[graph.end(leg) as usize].min(LONG)
                + self.ways_on(leg)
                + self.crowd(self.end(leg), others)
                + if kept { KEPT } else { 0.0 }
                - 0.02 * time;
            let likes = worth + liked * self.liking(leg);
            if best.as_ref().is_none_or(|best| likes > best.0) {
                let begin = begin_of(at, legs[0]);
                best = Some((likes, Flight { legs, begin, worth }));
            }
        }
        best.map(|(_, flight)| flight).or_else(|| {
            // Nowhere's safe: where they're the least before it.
            (at.begins.iter())
                .map(|&(leg, s, time)| {
                    let length = self.length(leg);
                    let rest = if leg.forward { length - s } else { s };
                    let end = time + pace.time_along(net, &[leg], 0.0, rest);
                    (hand(leg, end), (leg, s, time))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(hand, begin)| Flight {
                    legs: vec![begin.0],
                    begin,
                    worth: hand,
                })
        })
    }

    /// Where a car is along its flight, every second from now.
    pub(super) fn points(&self, pace: &Pace, flight: &Flight) -> Vec<OnRoad> {
        let net = &*self.ground.net;
        let (first, s, begins) = flight.begin;
        let on = |leg: Leg, s: f32| OnRoad {
            stretch: leg.stretch,
            s,
        };
        let mut points = vec![on(first, s)];
        // (Turning round first it's about where it is until then.)
        let mut time = begins;
        for (i, &leg) in flight.legs.iter().enumerate() {
            let length = self.length(leg);
            let from = match (i, leg.forward) {
                (0, _) => s,
                (_, true) => 0.0,
                (_, false) => length,
            };
            let to = if leg.forward { length } else { 0.0 };
            if i > 0 {
                time += pace.turn_time(net, flight.legs[i - 1], leg);
            }
            let takes = pace.time_along(net, &[leg], from, to);
            while points.len() < FORESEEN && (points.len() as f32) < time + takes {
                let share = ((points.len() as f32 - time) / takes.max(1e-3)).max(0.0);
                points.push(on(leg, from + (to - from) * share));
            }
            time += takes;
        }
        points
    }

    /// When the chaser `k` meets a car that's at `way` every second (s, being late counted `LATE`
    /// times), and where.
    pub(super) fn meets(&self, k: usize, reach: &Reach, way: &[OnRoad]) -> (f32, OnRoad) {
        let mut best = (f32::INFINITY, way[0]);
        for (time, &on) in way.iter().enumerate() {
            let time = time as f32;
            let late = (reach.at(&self.ground.net, &self.cars[k].1, on) - time).max(0.0);
            let cost = time + LATE * late;
            if cost < best.0 {
                best = (cost, on);
            }
            if late <= 0.0 {
                break;
            }
        }
        best
    }
}

/// The beginning of a flight whose first leg is `leg`.
fn begin_of(at: &Placed, leg: Leg) -> Begin {
    (at.begins.iter().copied())
        .find(|(begins, ..)| *begins == leg)
        .unwrap_or(at.begins[0])
}

/// Where on the roads a car is, and how it can go on from there.
fn placed(net: &Net, seen: &Seen) -> Option<Placed> {
    let (at, speed) = (seen.car.at, seen.car.velocity.length());
    let faces = if speed > 2.0 {
        seen.car.velocity / speed
    } else {
        seen.car.forward
    };
    let along = |on: OnRoad| faces.dot(net.graph.stretches[on.stretch as usize].way(on.s));
    let beside = (net.near(at, 15.0).into_iter())
        .filter(|beside| net.core(beside.on.stretch) && net.is_at(beside.on, seen.height))
        .min_by(|a, b| {
            let cost = |b: &super::net::Beside| b.off + 3.0 * (1.0 - along(b.on).abs());
            cost(a).total_cmp(&cost(b))
        })
        .or_else(|| net.nearest(at))?;
    let off = beside.off - beside.width / 2.0;
    let away = PULLS_AWAY * (1.0 - speed / AT_SPEED).max(0.0);
    let on = beside.on;
    let leg = Leg {
        stretch: on.stretch,
        forward: along(on) >= 0.0,
    };
    let begins = if off > OFF {
        // (Coming onto the road it goes either way.)
        let time = away + 2.0 + off / OPEN;
        vec![(leg, on.s, time), (back(leg), on.s, time)]
    } else {
        begins_on(net, speed, (leg, on.s))
    };
    // (After somebody it goes against a one-way road too.)
    let wrong = |&(leg, ..): &Begin| seen.chases || !net.wrong_way(leg);
    let right: Vec<Begin> = begins.iter().copied().filter(wrong).collect();
    Some(Placed {
        begins: if right.is_empty() { begins } else { right },
        on,
        off: if off > OFF { off } else { 0.0 },
    })
}

/// How a car on `leg`, `s` along its stretch (m), goes on at `speed` (m/s): straight on, or back.
pub(super) fn begins_on(net: &Net, speed: f32, (leg, s): (Leg, f32)) -> Vec<Begin> {
    let away = PULLS_AWAY * (1.0 - speed / AT_SPEED).max(0.0);
    // (It has to stop first to turn round.)
    let length = net.graph.stretches[leg.stretch as usize].length();
    let stops = speed * speed / (2.0 * SLOWS);
    let stood = if leg.forward { s + stops } else { s - stops };
    let round = away + speed / SLOWS + net.turning_round(leg);
    vec![(leg, s, away), (back(leg), stood.clamp(0.0, length), round)]
}

/// Traffic this near (m) is looked at for the last metres into another car, with so much room
/// beside it (m).
const CLOSE: f32 = 80.0;
const BESIDE: f32 = 0.4;

/// Standing with a traffic car this near (m) waiting for it for so long (s), it goes on to stand
/// where there's a lane free beside it: on a road so wide (m), so far from its ends and from here
/// (m), looked for so far round (m).
const WAITED_FOR: (f32, f32) = (16.0, 6.0);
const PASSABLE: f32 = 5.0;
const ELSEWHERE: f32 = 25.0;
const LOOKS_ROUND: f32 = 200.0;

/// An AI car of a round of a game with chasers.
pub struct Player {
    pub(super) id: PlayerId,
    mind: Shared,
    pub roam: roam::Driver,
    pub(super) step: u64,
    plan: Option<Plan>,
    /// For how long it's got nowhere by going straight at a car (s), and
    /// until when it doesn't (steps).
    pub(super) nowhere: f32,
    pub(super) leaves: u64,
    /// For how long it's been at slow moves (s), and what it was as it last took up a plan.
    moving: f32,
    chases: bool,
    /// Going straight at the car it's after.
    pub ramming: bool,
    /// Its look ahead for the last metres.
    pub(super) attack: Attack,
    /// The same of one that flees.
    pub(super) dodge: Dodge,
    /// Holding one that's been stopped.
    pub(super) hold: Hold,
    /// The hunted getting out from among the hunters (`hunted`).
    pub(super) boxed: Boxed,
    pub(super) others: Vec<Other>,
    /// The traffic close by.
    pub(super) traffic: Vec<Vehicle>,
    /// The mind knows of legs traffic blocks for it.
    blocked: bool,
    /// For how long some of it has waited for it standing (s), and where it's to stand then, in
    /// place of where it was to.
    waited_for: f32,
    aside: Option<(Vec2, Vec2)>,
}

impl Player {
    /// The car of the player `id`, driven with `skill`.
    pub fn new(id: PlayerId, mind: Shared, skill: f32) -> Self {
        let roam = {
            let mind = mind.lock().unwrap();
            roam::Driver::new(mind.ground.net.clone(), mind.desk.clone(), skill)
        };
        Self {
            id,
            mind,
            roam,
            step: 0,
            plan: None,
            nowhere: 0.0,
            leaves: 0,
            moving: 0.0,
            chases: false,
            ramming: false,
            attack: Attack::default(),
            dodge: Dodge::default(),
            hold: Hold::default(),
            boxed: Boxed::default(),
            others: Vec::new(),
            traffic: Vec::new(),
            blocked: false,
            waited_for: 0.0,
            aside: None,
        }
    }

    pub fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref()
    }

    /// The input for `car`'s next step (`Sense::others` as the round's cars are known, not
    /// from it).
    pub fn drive(&mut self, car: &mut Car, sense: &Sense) -> DriverInput {
        self.step += 1;
        let at = car.body.position.xz();
        let mut target = None;
        let mut before = None;
        let mut able = None;
        let mut them: Vec<(Seen, Able)> = Vec::new();
        let (desk, touch_counts, held, seed);
        {
            let Ok(mut mind) = self.mind.lock() else {
                return DriverInput::for_car(car);
            };
            if matches!(self.plan, Some(Plan::Escape { .. })) {
                let own = mind.own.entry(self.id).or_default();
                own.on = self.roam.on();
                if own.tight.len() != self.roam.tight().len() {
                    own.tight = self.roam.tight().to_vec();
                }
            }
            let blocked = self.roam.shut().next().is_some();
            if blocked || self.blocked {
                self.blocked = blocked;
                mind.shut.retain(|(id, ..)| *id != self.id);
                let shut = self.roam.shut().map(|(leg, more)| (self.id, leg, more));
                mind.shut.extend(shut);
            }
            desk = mind.desk.clone();
            seed = mind.seed;
            touch_counts = !matches!(mind.rule, Rule::Hunt { tag: false, .. });
            held = matches!(mind.rule, Rule::Hunt { head_start, .. } if mind.step as f32 * STEP < head_start);
            let chases = (mind.seen.iter()).any(|seen| seen.id == self.id && seen.chases);
            // (Moves begun are done, or it'd shunt to and fro as others drive about: they come out
            // on a road, wherever it goes then. Not once it's a chaser itself.)
            self.moving = if self.roam.moves() {
                self.moving + STEP
            } else {
                0.0
            };
            let goes_on = self.moving > 0.0 && self.moving < FINISHES && chases == self.chases;
            // (Stopping one goes over them.)
            let presses = matches!(mind.plan(self.id), Some(Plan::Press { .. }));
            if (self.step + u64::from(self.id)).is_multiple_of(LOOKS) && (!goes_on || presses) {
                self.plan = mind.plan(self.id).cloned();
                self.chases = chases;
            }
            // (It doesn't mind the ones it's to touch.)
            self.others.clear();
            self.others.extend(
                (mind.seen.iter())
                    .filter(|seen| seen.id != self.id && !(chases && !seen.chases))
                    .filter(|seen| seen.car.at.distance_squared(at) < SEE * SEE)
                    .map(|seen| seen.car),
            );
            if !chases && matches!(self.plan, Some(Plan::Escape { .. })) {
                them.extend(
                    (mind.seen.iter())
                        .filter(|seen| seen.chases)
                        .filter_map(|seen| match mind.paces.get(&seen.id)? {
                            Known::Made(paces) => Some((*seen, Able::of(&paces[1], &seen.car))),
                            Known::Coming(_) => None,
                        }),
                );
            }
            if chases {
                // The nearest one to catch, whoever it's after.
                target = (mind.seen.iter())
                    .filter(|seen| !seen.chases)
                    .min_by(|a, b| {
                        let far = |seen: &Seen| seen.car.at.distance_squared(at);
                        far(a).total_cmp(&far(b))
                    })
                    .copied();
                before = target.and_then(|target| front::before(&mind.seen, self.id, &target));
                // (What its car can do anybody knows.)
                able = target.and_then(|target| match mind.paces.get(&target.id)? {
                    Known::Made(paces) => Some(Able::of(&paces[0], &target.car)),
                    Known::Coming(_) => None,
                });
            }
        }
        self.traffic.clear();
        self.traffic.extend(
            (sense.traffic.iter())
                .filter(|there| there.car.at.distance_squared(at) < CLOSE * CLOSE),
        );
        let stands = match self.plan {
            Some(Plan::Stand(at)) => Some(self.out_of_the_way(car, at)),
            _ => None,
        };
        self.roam.want(self.plan.as_ref().map(|plan| match plan {
            Plan::Stand(at) => Want::To {
                at: stands.unwrap_or(*at),
                stop: true,
            },
            Plan::Flee(legs) | Plan::Escape { legs, .. } => Want::Along(legs.clone()),
            Plan::Chase { by, .. } | Plan::Press { by, .. } => Want::To {
                at: *by,
                stop: false,
            },
        }));
        let sense = Sense {
            others: &self.others,
            ..*sense
        };
        let escapes = matches!(self.plan, Some(Plan::Escape { .. }));
        self.roam.evades = escapes.then_some(touch_counts);
        self.roam.is_after(self.chases);
        let mut input = self.roam.drive(car, &sense);
        let taken = sense.taken;
        if escapes && !taken {
            if car.hold <= 0.0 && car.drivetrain.running && !held && touch_counts {
                self.dodges(car, &them, seed, &desk, &mut input);
            }
            self.gets_away(car, &desk, held, &mut input);
        }
        self.ramming = false;
        // (Held at the start, it'd only stall.)
        let free = !taken && car.hold <= 0.0 && car.drivetrain.running;
        if let Some(target) = target.filter(|_| free) {
            if let Some((other, second)) = before {
                self.staggers(car, &target, (&other, second), &mut input);
            }
            match self.plan {
                Some(Plan::Press { station, .. }) => {
                    self.press(car, (&target, able), station, &desk, &mut input)
                }
                _ if touch_counts => {
                    self.attack(car, (&target, able), Aim::Touch, &desk, &mut input)
                }
                _ => self.ram(car, &target, &mut input),
            }
        }
        input
    }

    /// Where to stand that's to stand at `place`: there, till traffic waits for it.
    fn out_of_the_way(&mut self, car: &Car, place: Vec2) -> Vec2 {
        self.aside = self.aside.filter(|(of, _)| *of == place);
        let at = car.body.position.xz();
        let waits = |there: &Vehicle| {
            let to = at - there.car.at;
            there.car.velocity.length() < 0.5
                && to.length() < WAITED_FOR.0
                && to.dot(there.car.forward) > 0.7 * to.length()
        };
        let stands = car.body.velocity.length() < 0.5;
        self.waited_for = if stands && self.traffic.iter().any(waits) {
            self.waited_for + STEP
        } else {
            0.0
        };
        if self.waited_for > WAITED_FOR.1 {
            self.waited_for = 0.0;
            let net = self.roam.net();
            let forward = Pose::of(car).forward;
            // (With no wide road about, on along a narrow one: what waits gets on too.)
            let nearer = |a: &(bool, f32, Vec2), b: &(bool, f32, Vec2)| {
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            };
            let free = (net.near(at, LOOKS_ROUND).into_iter())
                .filter(|beside| net.core(beside.on.stretch))
                .filter_map(|beside| {
                    let stretch = &net.graph.stretches[beside.on.stretch as usize];
                    let length = stretch.length();
                    // (The nearest far enough along it either way.)
                    [0.0, -ELSEWHERE, ELSEWHERE]
                        .map(|on| beside.on.s + on)
                        .into_iter()
                        .filter(|s| (ELSEWHERE..=length - ELSEWHERE).contains(s))
                        .map(|s| OnRoad { s, ..beside.on })
                        .map(|on| {
                            let narrow = net.width(on) < PASSABLE;
                            let way = stretch.way(on.s) * stretch.way(on.s).dot(forward).signum();
                            let right = Vec2::new(-way.y, way.x);
                            let to = net.point(on) + right * net.width(on) / 2.0;
                            (narrow, to.distance(at), to)
                        })
                        .filter(|(_, far, _)| *far >= ELSEWHERE - 5.0)
                        .min_by(nearer)
                })
                .min_by(nearer);
            self.aside = free.map(|(.., to)| (place, to)).or(self.aside);
        }
        self.aside.map_or(place, |(_, to)| to)
    }

    /// The last metres into `target`: `input` goes straight at it, if it can.
    pub(super) fn ram(&mut self, car: &Car, target: &Seen, input: &mut DriverInput) {
        let pose = Pose::of(car);
        let shape = Shape::of(&car.setup, wet_of(car));
        let middle = pose.rear + pose.forward * shape.ahead;
        let to = target.car.at - middle;
        let far = to.length();
        let way = to / far.max(1e-3);
        let gap = (far - shape.half.x - target.car.half_width).max(0.0);
        let speed = car.forward_speed();
        let theirs = target.car.velocity;
        let ahead = theirs.dot(pose.forward);
        // How fast it's to be going when it touches it, and what's too fast from here.
        let touch = if ahead < -1.0 {
            HEAD_ON
        } else {
            (ahead + TAG).max(TAG)
        };
        let most = (touch * touch + 2.0 * SLOWS * gap).sqrt();
        let slowing = (speed * speed - touch * touch).max(0.0) / (2.0 * SLOWS);
        let level = (target.height - car.body.position.y).abs() < 2.0;
        // (One going across its way is turned after along the road, till it's near.)
        let across = theirs.perp_dot(pose.forward).abs() > 0.5 * theirs.length();
        let reach = if across && theirs.length() > STANDS {
            NEAR
        } else {
            NEAR + slowing
        };
        if gap > reach || !level || pose.forward.dot(way) < 0.3 {
            return;
        }
        let in_line = (to.perp_dot(pose.forward)).abs() < shape.half.y + target.car.half_length;
        if in_line && speed > most + 1.0 {
            (input.throttle, input.brake) = (0.0, ((speed - most) * 0.3).min(1.0));
        }
        let meets = (gap / (speed - theirs.dot(way)).max(3.0)).min(LEAD);
        let aim = target.car.at + theirs * meets;
        self.straight_at(car, (&pose, &shape), aim, most, input);
    }

    /// `input` steers for `aim` whatever the road, at up to `most` (m/s), if it gets there
    /// (`clear`); whether it does.
    pub(super) fn straight_at(
        &mut self,
        car: &Car,
        (pose, shape): (&Pose, &Shape),
        aim: Vec2,
        most: f32,
        input: &mut DriverInput,
    ) -> bool {
        if self.step < self.leaves || car.drivetrain.selected_gear() < 1 {
            return false;
        }
        let speed = car.forward_speed();
        let from_rear = aim - pose.rear;
        let left = Vec2::new(pose.forward.y, -pose.forward.x);
        let bend = 2.0 * from_rear.dot(left) / from_rear.length_squared().max(1.0);
        let turns = Turns::of(&car.setup);
        if bend.abs() > turns.tightest
            || !self.clear(shape, pose, aim)
            || self.runs_into(shape, pose, aim, speed)
        {
            return false;
        }
        let wheelbase = shape.wheelbase;
        input.steer = (crate::maths::atan(wheelbase * bend) / car.setup.max_steer).clamp(-1.0, 1.0);
        let grip = self.roam.pace().map_or(6.0, |pace| pace.grip.lateral);
        let most = most.min((grip / bend.abs().max(1e-3)).sqrt());
        let pedal = 0.4 * (most - speed);
        (input.throttle, input.brake) = (pedal.clamp(0.0, 1.0), (-pedal).clamp(0.0, 1.0));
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
        true
    }

    /// Whether traffic is in the way straight to `aim`, or will be by the time it gets there at
    /// `speed` (m/s).
    fn runs_into(&self, shape: &Shape, pose: &Pose, aim: Vec2, speed: f32) -> bool {
        let front = pose.rear + pose.forward * shape.ahead;
        let far = aim.distance(front);
        let way = (aim - front) / far.max(1e-3);
        self.traffic.iter().any(|there| {
            let car = &there.car;
            let (c, n) = (car.forward.dot(way).abs(), car.forward.perp_dot(way).abs());
            let long = car.half_length * c + car.half_width * n + shape.half.x;
            let wide = car.half_length * n + car.half_width * c + shape.half.y + BESIDE;
            // (Where it is as the car comes by.)
            (there.height - pose.height).abs() < 2.5
                && [0.0, 0.5, 1.0].into_iter().any(|share| {
                    let gets = far * share;
                    let to = car.at + car.velocity * (gets / speed.max(4.0)) - front - way * gets;
                    let along = to.dot(way);
                    to.perp_dot(way).abs() < wide
                        && (-long - gets..long + far - gets).contains(&along)
                })
        })
    }

    /// Whether the car gets straight to `aim`: nothing in the way, ground it can drive on, and no
    /// more off the road than the last metres.
    fn clear(&self, shape: &Shape, pose: &Pose, aim: Vec2) -> bool {
        const EVERY: f32 = 1.5;
        let net = self.roam.net();
        let far = aim.distance(pose.rear);
        let way = (aim - pose.rear) / far.max(1e-3);
        let count = ((far - shape.ahead) / EVERY).ceil().max(1.0) as usize;
        let mut height = pose.height;
        let mut off = 0.0;
        for i in 0..count {
            let p = pose.rear + way * (i as f32 * EVERY + shape.ahead);
            let ground = net.terrain.ground(p.x, p.y, height + 0.5);
            if i > 0 && (ground.height - height).abs() > BANK * EVERY || !drivable(ground.surface) {
                return false;
            }
            height = ground.height;
            if !laid(ground.surface) && net.terrain.lot_at(p).is_none() {
                off += EVERY;
            }
            if off > OFF_ROAD || touches(net, shape, (p - way * shape.ahead, way), height + 0.5) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
pub(super) mod tests;
