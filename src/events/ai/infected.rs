//! How AI cars play Infected, clean and infected: where each goes, all by `roam::Driver` (`Want`),
//! and an infected one's last metres into a clean car.
//!
//! One `Mind` per round thinks for all its AI cars at once, every `THINK` steps: it knows where
//! every car is and who's infected (as the players see it on the map), never who will be. What it
//! works out (`Board::think`) is done at the round's `Desk` and taken up `TAKES` steps later, so
//! nothing heavy is in a step; each car takes its new `Plan` up in a step of its own.
//!
//! What it reckons with is time on the roads: how soon each car is everywhere (`net::Reach`, by its
//! own `Pace`).
//!
//! - Nobody infected yet: each to a place far from the others with several ways out (`spread`).
//! - Clean: a way (`flight`) is safe as far as the car is at each junction before any infected
//!   car can be. It takes the safe way with the most time in hand that ends where there are several
//!   ways on, never into a dead end if there's another; while nobody infected is within `CALM` of it,
//!   it stands where it is, or goes to stand somewhere better.
//! - Infected: each clean car is expected to flee the same way. A chaser goes to where it first
//!   meets it there, or is the least late (`meets`). Chasers share the clean cars out by that time,
//!   the next one on the same car against the way it has left with the others after it, so they come
//!   from several sides. It changes its mind only for something clearly better (`KEEP`).
//! - The last metres (`Player::ram`): straight at where the clean car will be, a little faster than
//!   it (`TAG`), so the touch doesn't wreck either; off the road too, but not farther than
//!   `OFF_ROAD`.

use std::sync::{Arc, Mutex};

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::manoeuvre::{Pose, Shape, touches};
use super::net::{Begin, Net, Pace, Reach, back};
use super::roam::{self, Desk, Not, Want, Work, wet_of};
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

/// Clean, with nobody infected nearer than this (s), it stands.
const CALM: f32 = 18.0;
/// The time in hand that's as good as any (s), and how soon nobody's there that's as good as
/// any.
const IN_HAND: f32 = 8.0;
const LONG: f32 = 60.0;
/// A way is safe with so much in hand at each junction (s).
const SAFE: f32 = 0.8;
/// How far ahead a flight is looked at (s).
const AHEAD: f32 = 45.0;
/// What a place is worth (s): each second until someone's there, each way on (two at most), being
/// in a dead end, being near where another clean one goes (within `CROWDED`, m), and what it goes
/// for already.
const FAR: f32 = 0.25;
const WAY_ON: f32 = 2.0;
const DEAD_END: f32 = -20.0;
const CROWD: f32 = -4.0;
const CROWDED: f32 = 150.0;
const KEPT: f32 = 4.0;
/// Standing, it goes somewhere else only if that's worth so much more (s).
const BETTER: f32 = 6.0;
/// It stands so far short of a junction (m).
const SHORT_OF: f32 = 12.0;

/// A chaser reckons with where a clean car is in up to so long (s), looked at every second.
const FORESEEN: usize = 24;
/// Being late counts so much more than the time itself.
const LATE: f32 = 1.5;
/// Each chaser on a clean car already makes it so much less worth going after (s), being after it
/// already so much more.
const SHARED: f32 = 7.0;
const KEEP: f32 = 4.0;

/// Off the road by more than this past its edge (m) a car is somewhere else.
const OFF: f32 = 2.0;
/// Over open ground it's reckoned to go this fast (m/s).
const OPEN: f32 = 4.0;
/// A standing car takes this much longer than one at speed (s), over so much (m/s).
const PULLS_AWAY: f32 = 1.5;
const AT_SPEED: f32 = 12.0;

/// The last metres: from this near (m, between them) or as far as it takes to slow down for
/// it, at so much more than the clean car's speed (m/s), slowing down for that so hard (m/s²).
const NEAR: f32 = 9.0;
const TAG: f32 = 4.5;
const SLOWS: f32 = 5.0;
/// Slower than this (m/s) a car stands.
const STANDS: f32 = 2.0;
/// Coming at each other it goes no faster than this (m/s).
const HEAD_ON: f32 = 4.0;
/// It aims where the other is this long on at most (s).
const LEAD: f32 = 0.8;
/// Off the road for no more than this (m), up banks no steeper than this (m a metre).
const OFF_ROAD: f32 = 10.0;
const BANK: f32 = 0.3;
/// Having got nowhere by it for so long (s) it leaves it for so long (s).
const NOWHERE: f32 = 1.5;
const LEAVES: f32 = 4.0;
/// Slow moves are finished before it looks for a new plan, for so long at most (s).
const FINISHES: f32 = 12.0;

/// The ground Infected's AI cars play on, made as the event comes on the map.
#[derive(Clone)]
pub struct Ground {
    pub net: Arc<Net>,
    /// The stretches that don't end in a dead end (`Net::leading_on`).
    leads_on: Arc<Vec<bool>>,
}

impl Ground {
    /// The roads of `terrain` inside the area, whose fence stands there.
    pub fn new(
        terrain: &Terrain,
        fence: Arc<Obstacles>,
        area: &crate::events::infected::Area,
    ) -> Self {
        let net = Net::new(terrain, fence, Some(&|p| area.contains(p)));
        Self {
            leads_on: Arc::new(net.leading_on()),
            net: Arc::new(net),
        }
    }
}

/// A car of the round as the server has it now.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub id: PlayerId,
    pub infected: bool,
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
    /// After this clean car, by way of there (standing there, it's to be come to and touched).
    Chase { whom: PlayerId, by: Vec2 },
}

type Plans = HashMap<PlayerId, Plan>;

/// A car's pace, or its making.
enum Known {
    Made(Arc<Pace>),
    Coming(Work<Pace>),
}

/// What a round's AI cars know and think, all together.
pub struct Mind {
    ground: Ground,
    desk: Desk,
    skill: f32,
    /// How long until someone's infected, from the start (s).
    spread: f32,
    step: u64,
    seen: Vec<Seen>,
    paces: HashMap<PlayerId, Known>,
    plans: Plans,
    work: Option<(u64, Work<Plans>)>,
}

/// A round's mind, shared by its cars.
pub type Shared = Arc<Mutex<Mind>>;

impl Mind {
    /// For a round on `ground` whose first is infected `spread` seconds after its start.
    pub fn new(ground: Ground, desk: Desk, spread: f32) -> Self {
        Self {
            ground,
            desk,
            skill: 1.0,
            spread,
            step: 0,
            seen: Vec::new(),
            paces: HashMap::default(),
            plans: Plans::default(),
            work: None,
        }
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
                    Ok(pace) => *known = Known::Made(Arc::new(*pace)),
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
                    Known::Made(pace) => Some((*seen, pace.clone())),
                    Known::Coming(_) => None,
                })
                .collect();
            let board = Board {
                ground: self.ground.clone(),
                cars,
                plans: self.plans.clone(),
                left: self.spread - self.step as f32 * STEP,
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
struct Board {
    ground: Ground,
    cars: Vec<(Seen, Arc<Pace>)>,
    plans: Plans,
    /// Until the first is infected (s).
    left: f32,
}

/// Where a car is, on the roads.
struct Placed {
    begins: Vec<Begin>,
    on: OnRoad,
    /// How far off its road's edge (m).
    off: f32,
}

/// A way to flee: its legs, how far along its first it begins (m), and what it's worth (s).
struct Flight {
    legs: Vec<Leg>,
    begin: Begin,
    worth: f32,
}

impl Board {
    fn think(&self) -> Plans {
        let net = &*self.ground.net;
        let placed: Vec<Option<Placed>> = (self.cars.iter())
            .map(|(seen, _)| placed(net, seen))
            .collect();
        let reach: Vec<Option<Reach>> = (self.cars.iter().zip(&placed))
            .map(|((_, pace), placed)| {
                let begins = placed.as_ref()?.begins.clone();
                Some(Reach::new(net, pace, begins, |_, _| true))
            })
            .collect();
        let mut plans = Plans::default();
        let infected: Vec<usize> = (0..self.cars.len())
            .filter(|&i| self.cars[i].0.infected)
            .collect();
        if infected.is_empty() {
            self.spread(&placed, &reach, &mut plans);
            return plans;
        }
        let chasers: Vec<&Reach> = infected.iter().filter_map(|&i| reach[i].as_ref()).collect();
        let danger = self.danger(&chasers);
        // The clean AI cars, one after the other: each keeps away from where the others go.
        let mut goals: Vec<(PlayerId, Vec2)> = (self.cars.iter())
            .filter(|(seen, _)| !seen.infected)
            .map(|(seen, _)| (seen.id, seen.car.at))
            .collect();
        for (i, (seen, pace)) in self.cars.iter().enumerate() {
            if seen.infected || !seen.ai {
                continue;
            }
            let Some(at) = &placed[i] else {
                continue;
            };
            let soon = (chasers.iter().zip(&infected))
                .map(|(reach, &k)| reach.at(net, &self.cars[k].1, at.on))
                .fold(f32::INFINITY, f32::min);
            let others: Vec<Vec2> = (goals.iter())
                .filter(|(id, _)| *id != seen.id)
                .map(|(_, at)| *at)
                .collect();
            let calm = soon > CALM;
            let flight = self.flight(seen, pace, at, &danger, &others);
            let here = self.worth_here(at, soon, seen.car.at, &others);
            let plan = match flight {
                Some(flight) if !calm => Plan::Flee(flight.legs),
                Some(flight) if flight.worth > here + BETTER => {
                    Plan::Stand(self.short_of(*flight.legs.last().unwrap()))
                }
                _ => match self.plans.get(&seen.id) {
                    Some(Plan::Stand(at)) => Plan::Stand(*at),
                    _ => Plan::Stand(self.pulls_up(seen, at)),
                },
            };
            let goal = match &plan {
                Plan::Stand(at) => *at,
                Plan::Flee(legs) => self.end(*legs.last().unwrap()),
                Plan::Chase { by, .. } => *by,
            };
            if let Some(mine) = goals.iter_mut().find(|(id, _)| *id == seen.id) {
                mine.1 = goal;
            }
            plans.insert(seen.id, plan);
        }
        self.chase(&placed, &reach, &infected, &mut plans);
        plans
    }

    fn end(&self, leg: Leg) -> Vec2 {
        let length = self.length(leg);
        self.ground.net.point(OnRoad {
            stretch: leg.stretch,
            s: if leg.forward { length } else { 0.0 },
        })
    }

    fn length(&self, leg: Leg) -> f32 {
        self.ground.net.graph.stretches[leg.stretch as usize].length()
    }

    /// A little short of the end of `leg`.
    fn short_of(&self, leg: Leg) -> Vec2 {
        let length = self.length(leg);
        let short = SHORT_OF.min(length / 2.0);
        self.ground.net.point(OnRoad {
            stretch: leg.stretch,
            s: if leg.forward { length - short } else { short },
        })
    }

    /// Where a car stops that goes on standing: where it is, or where it comes to a stand on its
    /// road.
    fn pulls_up(&self, seen: &Seen, at: &Placed) -> Vec2 {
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
    fn danger(&self, chasers: &[&Reach]) -> Vec<f32> {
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

    /// What the ways on from the end of `leg` are worth (s).
    fn ways_on(&self, leg: Leg) -> f32 {
        let (net, leads_on) = (&*self.ground.net, &*self.ground.leads_on);
        let on = (net.onwards(leg))
            .filter(|next| leads_on[next.stretch as usize] && !net.wrong_way(*next))
            .count();
        match on {
            0 => DEAD_END,
            on => WAY_ON * (on.min(3) - 1) as f32,
        }
    }

    fn crowd(&self, at: Vec2, others: &[Vec2]) -> f32 {
        let near = |other: &&Vec2| other.distance(at) < CROWDED;
        CROWD * others.iter().filter(near).count() as f32
    }

    /// What standing where it is is worth.
    fn worth_here(&self, at: &Placed, soon: f32, p: Vec2, others: &[Vec2]) -> f32 {
        let leads = self.ground.leads_on[at.on.stretch as usize] && at.off <= 0.0;
        soon.min(IN_HAND)
            + FAR * soon.min(LONG)
            + if leads { 0.0 } else { DEAD_END / 2.0 }
            + self.crowd(p, others)
    }

    /// The best way away from where the `danger` is, being elsewhere than the `others` go.
    fn flight(
        &self,
        seen: &Seen,
        pace: &Pace,
        at: &Placed,
        danger: &[f32],
        others: &[Vec2],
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
        let mut best: Option<Flight> = None;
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
            if best.as_ref().is_none_or(|best| worth > best.worth) {
                best = Some(Flight {
                    begin: begin_of(at, legs[0]),
                    legs,
                    worth,
                });
            }
        }
        best.or_else(|| {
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

    /// Nobody infected yet: each AI car far from where the others are or go.
    fn spread(&self, placed: &[Option<Placed>], reach: &[Option<Reach>], plans: &mut Plans) {
        let mut goals: Vec<Vec2> = (self.cars.iter())
            .map(|(seen, _)| match self.plans.get(&seen.id) {
                Some(Plan::Stand(at)) => *at,
                _ => seen.car.at,
            })
            .collect();
        for (i, (seen, _)) in self.cars.iter().enumerate() {
            if !seen.ai || placed[i].is_none() {
                continue;
            }
            let Some(reach) = &reach[i] else {
                continue;
            };
            let worth = |at: Vec2, ways: f32| {
                // (Where the others are now counts less than where they go.)
                let near = (goals.iter().zip(&self.cars).enumerate())
                    .filter(|(k, _)| *k != i)
                    .map(|(_, (goal, (other, _)))| {
                        goal.distance(at).min(2.0 * other.car.at.distance(at))
                    })
                    .fold(f32::INFINITY, f32::min);
                near.min(500.0) / AT_SPEED + ways
            };
            // (Where it can be by then, and a while after.)
            let best = (reach.ends())
                .filter(|(_, time)| *time < self.left.max(5.0) + 5.0)
                .map(|(leg, time)| (leg, worth(self.end(leg), self.ways_on(leg)) - 0.05 * time))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((leg, best)) = best else {
                continue;
            };
            let to = match self.plans.get(&seen.id) {
                Some(Plan::Stand(at)) if worth(*at, WAY_ON) + BETTER > best => *at,
                _ => self.short_of(leg),
            };
            goals[i] = to;
            plans.insert(seen.id, Plan::Stand(to));
        }
    }

    /// The infected AI cars, each after a clean one.
    fn chase(
        &self,
        placed: &[Option<Placed>],
        reach: &[Option<Reach>],
        infected: &[usize],
        plans: &mut Plans,
    ) {
        let clean: Vec<usize> = (0..self.cars.len())
            .filter(|&i| !self.cars[i].0.infected && placed[i].is_some())
            .collect();
        // Where each clean one is expected to be, with those already after it.
        let foreseen = |c: usize, after: &[usize]| -> Vec<OnRoad> {
            let (seen, pace) = &self.cars[c];
            let at = placed[c].as_ref().unwrap();
            if seen.car.velocity.length() < 1.0 || after.is_empty() {
                return vec![at.on];
            }
            let after: Vec<&Reach> = after.iter().filter_map(|&k| reach[k].as_ref()).collect();
            let flight = self.flight(seen, pace, at, &self.danger(&after), &[]);
            flight.map_or(vec![at.on], |flight| self.points(pace, &flight))
        };
        // A player's infected car is after whoever it's soonest at.
        let mut after: Vec<Vec<usize>> = vec![Vec::new(); clean.len()];
        let soonest = |k: usize| {
            let reach = reach[k].as_ref()?;
            (0..clean.len()).min_by(|&a, &b| {
                let time = |c: usize| {
                    let on = placed[clean[c]].as_ref().unwrap().on;
                    reach.at(&self.ground.net, &self.cars[k].1, on)
                };
                time(a).total_cmp(&time(b))
            })
        };
        for &k in infected.iter().filter(|&&k| !self.cars[k].0.ai) {
            if let Some(c) = soonest(k) {
                after[c].push(k);
            }
        }
        let mut free: Vec<usize> = (infected.iter().copied())
            .filter(|&k| self.cars[k].0.ai && reach[k].is_some())
            .collect();
        while !free.is_empty() && !clean.is_empty() {
            let mut best: Option<(f32, usize, usize, Vec2)> = None;
            for (c, &whom) in clean.iter().enumerate() {
                let (target, _) = &self.cars[whom];
                for (f, &k) in free.iter().enumerate() {
                    let mut with = after[c].clone();
                    with.push(k);
                    // (Alone after it, against the way it flees from it; else the way it has left
                    // with the others.)
                    let way = foreseen(
                        whom,
                        if after[c].is_empty() {
                            &with
                        } else {
                            &after[c]
                        },
                    );
                    let (time, on) = self.meets(k, reach[k].as_ref().unwrap(), &way);
                    let kept = matches!(
                        self.plans.get(&self.cars[k].0.id),
                        Some(Plan::Chase { whom, .. }) if *whom == target.id
                    );
                    let at = placed[whom].as_ref().unwrap();
                    let cost = time + SHARED * after[c].len() as f32 + at.off.max(0.0) / OPEN
                        - if kept { KEEP } else { 0.0 };
                    if best.is_none_or(|best| cost < best.0) {
                        let by = if at.off > 0.0 || on == at.on {
                            target.car.at
                        } else {
                            self.ground.net.point(on)
                        };
                        best = Some((cost, f, c, by));
                    }
                }
            }
            let Some((_, f, c, by)) = best else {
                break;
            };
            let k = free.swap_remove(f);
            after[c].push(k);
            let whom = self.cars[clean[c]].0.id;
            plans.insert(self.cars[k].0.id, Plan::Chase { whom, by });
        }
    }

    /// Where a car is along its flight, every second from now.
    fn points(&self, pace: &Pace, flight: &Flight) -> Vec<OnRoad> {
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
    fn meets(&self, k: usize, reach: &Reach, way: &[OnRoad]) -> (f32, OnRoad) {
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
        // (It has to stop first to turn round.)
        let length = net.graph.stretches[on.stretch as usize].length();
        let stops = speed * speed / (2.0 * SLOWS);
        let s = if leg.forward {
            on.s + stops
        } else {
            on.s - stops
        };
        let round = away + speed / SLOWS + net.turning_round(leg);
        vec![(leg, on.s, away), (back(leg), s.clamp(0.0, length), round)]
    };
    let wrong = |&(leg, ..): &Begin| !net.wrong_way(leg);
    let right: Vec<Begin> = begins.iter().copied().filter(wrong).collect();
    Some(Placed {
        begins: if right.is_empty() { begins } else { right },
        on,
        off: if off > OFF { off } else { 0.0 },
    })
}

/// An AI car of a round of Infected.
pub struct Player {
    id: PlayerId,
    mind: Shared,
    pub roam: roam::Driver,
    step: u64,
    plan: Option<Plan>,
    /// For how long it's got nowhere by going straight at a car (s), and
    /// until when it doesn't (steps).
    nowhere: f32,
    leaves: u64,
    /// For how long it's been at slow moves (s), and what it was as it last took up a plan.
    moving: f32,
    infected: bool,
    /// Going straight at the car it's after.
    pub ramming: bool,
    others: Vec<Other>,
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
            infected: false,
            ramming: false,
            others: Vec::new(),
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
        {
            let Ok(mind) = self.mind.lock() else {
                return DriverInput::for_car(car);
            };
            let infected = (mind.seen.iter()).any(|seen| seen.id == self.id && seen.infected);
            // (Moves begun are done, or it'd shunt to and fro as others drive about: they come out
            // on a road, wherever it goes then. Not once it's infected itself.)
            self.moving = if self.roam.moves() {
                self.moving + STEP
            } else {
                0.0
            };
            let goes_on = self.moving > 0.0 && self.moving < FINISHES && infected == self.infected;
            if (self.step + u64::from(self.id)).is_multiple_of(LOOKS) && !goes_on {
                self.plan = mind.plan(self.id).cloned();
                self.infected = infected;
            }
            // (It doesn't mind the ones it's to touch.)
            self.others.clear();
            self.others.extend(
                (mind.seen.iter())
                    .filter(|seen| seen.id != self.id && !(infected && !seen.infected))
                    .filter(|seen| seen.car.at.distance_squared(at) < SEE * SEE)
                    .map(|seen| seen.car),
            );
            if infected {
                // The nearest clean one, whoever it's after.
                target = (mind.seen.iter())
                    .filter(|seen| !seen.infected)
                    .min_by(|a, b| {
                        let far = |seen: &Seen| seen.car.at.distance_squared(at);
                        far(a).total_cmp(&far(b))
                    })
                    .copied();
            }
        }
        self.roam.want(self.plan.as_ref().map(|plan| match plan {
            Plan::Stand(at) => Want::To {
                at: *at,
                stop: true,
            },
            Plan::Flee(legs) => Want::Along(legs.clone()),
            Plan::Chase { by, .. } => Want::To {
                at: *by,
                stop: false,
            },
        }));
        let sense = Sense {
            others: &self.others,
            ..*sense
        };
        let mut input = self.roam.drive(car, &sense);
        self.ramming = false;
        if let Some(target) = target.filter(|_| !sense.taken && car.drivetrain.running) {
            self.ram(car, &target, &mut input);
        }
        input
    }

    /// The last metres into `target`: `input` goes straight at it, if it can.
    fn ram(&mut self, car: &Car, target: &Seen, input: &mut DriverInput) {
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
        if self.step < self.leaves || car.drivetrain.selected_gear() < 1 {
            return;
        }
        let meets = (gap / (speed - theirs.dot(way)).max(3.0)).min(LEAD);
        let aim = target.car.at + theirs * meets;
        let from_rear = aim - pose.rear;
        let left = Vec2::new(pose.forward.y, -pose.forward.x);
        let bend = 2.0 * from_rear.dot(left) / from_rear.length_squared().max(1.0);
        let turns = Turns::of(&car.setup);
        if bend.abs() > turns.tightest || !self.clear(&shape, &pose, aim) {
            return;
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
mod tests;
