//! Rounds with only AI cars, driven as the server does.

use std::time::{Duration, Instant};

use super::super::roam::tests::{Dice, gerach, off_track, place};
use super::super::traffic::{NEAR, Vehicle};
use super::*;
use crate::car::{Button, ResetRule};
use crate::heli::rescue::{Rescue, fly};
use crate::traffic::bench::{Bench, There};

pub mod attack;
mod front;
pub mod stop;

/// A car of a round.
pub struct One {
    pub name: String,
    pub car: Car,
    pub player: Player,
    pub rescue: Rescue,
    /// Since when it's a chaser (s), and by whom.
    pub chases: Option<f32>,
    pub by: Option<usize>,
    /// How often: called the helicopter, its engine cut by a crash, a run of touches with what
    /// stands there (and how long ago the last, s), gone straight at a car.
    pub rescues: u32,
    pub cuts: u32,
    pub touches: u32,
    pub touched: f32,
    pub rams: u32,
    pub running: bool,
    /// Not an AI car: it stands where it is with its brakes on, or is driven so.
    pub still: bool,
    pub driven: Option<Driven>,
    /// Standing though it wants to go somewhere (s, in a row, and at most).
    pub stood: f32,
    pub longest: f32,
    /// How often it hit traffic, and lost its engine by that; how long it has stood behind some,
    /// and at most (s).
    pub hits: u32,
    pub wrecks: u32,
    pub queued: f32,
    pub queue: f32,
    /// Not a chaser, with one within `HUNTED` of it (s): how often it went into a dead end, and
    /// how long it's been in one (s); caught there.
    pub dead_ends: u32,
    /// What it did in the last seconds (`TAG_OFF`).
    pub before: Vec<String>,
    pub in_dead_end: f32,
    pub caught_there: bool,
    /// How often it left the road by its line, by why (`WHY_OFF`); how long ago it last touched
    /// another car and was at slow moves or straight at one, and whether it's off now (s).
    pub offs: [u32; 5],
    pub met: f32,
    pub moved: f32,
    pub rammed: f32,
    pub off: f32,
    /// What it did lately, for `TAG_HITS`.
    log: std::collections::VecDeque<String>,
}

/// The traffic of a round.
pub struct Around {
    pub bench: Bench,
    pub cars: Vec<There>,
    /// Which car it last touched each of them with, and when (s).
    hits: HashMap<(usize, u32), f32>,
    /// For how long each has stood by a standing AI car (s), and the most any has.
    held: HashMap<u32, f32>,
    pub longest: f32,
}

impl Around {
    fn new(bench: Bench) -> Self {
        Self {
            bench,
            cars: Vec::new(),
            hits: default(),
            held: default(),
            longest: 0.0,
        }
    }

    fn seen(&self) -> Vec<Vehicle> {
        (self.cars.iter())
            .map(|there| Vehicle {
                car: Other::of(&there.body, &there.hull),
                height: there.body.position.y,
                signals: there.signals,
            })
            .collect()
    }
}

/// What drives a car that's no AI car of the round's.
pub type Driven = Box<dyn FnMut(&mut Car, &Sense) -> DriverInput + Send>;

/// Where a car goes on R from a place.
pub type Spot = Box<dyn Fn(Vec2) -> (Vec2, f32) + Send>;

/// Chased is one with a chaser this near (m).
const HUNTED: f32 = 250.0;
/// It's in a dead end once it has been for so long (s): not just past the junction's mouth.
const IN_IT: f32 = 3.0;
/// Out of a road with less than this of it behind (m) there's no way on.
const NO_WAY_ON: f32 = 400.0;
/// Why a car left the road.
const WHY_OFF: [&str; 5] = ["pushed", "attacking", "from moves", "passing", "in a bend"];

/// The stretches with no way on out of them: dead ends, and small pockets with one way in.
pub fn no_way_on(ground: &Ground) -> Vec<bool> {
    let graph = &ground.net.graph;
    let mut dead: Vec<bool> = ground.leads_on.iter().map(|on| !on).collect();
    for stretch in 0..graph.stretches.len() as u32 {
        for forward in [false, true] {
            let leg = Leg { stretch, forward };
            if dead[stretch as usize] || ground.behind(leg) > NO_WAY_ON {
                continue;
            }
            let mut stack = vec![leg];
            let mut inside = vec![stretch];
            while let Some(at) = stack.pop() {
                for next in ground.net.onwards(at) {
                    if !inside.contains(&next.stretch) {
                        inside.push(next.stretch);
                        stack.extend([next, back(next)]);
                    }
                }
            }
            inside.iter().for_each(|&i| dead[i as usize] = true);
        }
    }
    dead
}

/// The cars of a round.
pub struct Field {
    dead: Vec<bool>,
    pub terrain: Terrain,
    spot: Spot,
    pub mind: Shared,
    pub all: Vec<One>,
    pub time: f32,
    pub resets: bool,
    pub steps: u64,
    /// What a step's thinking took, each (with the desk's work, inline), and the mind's thoughts
    /// alone.
    pub thought: Vec<Duration>,
    pub minded: Vec<Duration>,
    /// How long chasers were close behind each other after the same car, and all chasing (s).
    pub in_line: f32,
    pub chasing: f32,
    pub traffic: Option<Around>,
}

impl Field {
    /// A round of `rule` on `ground` with these trims at `starts`, set down by the helicopter at
    /// the `spot` for where they are.
    pub fn new(
        terrain: Terrain,
        ground: Ground,
        rule: Rule,
        (trims, starts): (&[&str], &[(Vec2, f32)]),
        seed: u64,
        spot: Spot,
    ) -> Self {
        // (On threads as on a server: what's left is what a step costs, but no run repeats.)
        let desk = if std::env::var("TAG_THREADS").is_ok() {
            Desk::threads(2)
        } else {
            Desk::here()
        };
        let dead = no_way_on(&ground);
        let mind = Arc::new(Mutex::new(Mind::new(ground, desk, rule, seed)));
        let all = (trims.iter().enumerate())
            .map(|(i, trim)| {
                let (at, yaw) = starts[i];
                let mut car = Car::spawn_at(CarSetup::named(trim), &terrain, at.x, at.y, yaw);
                car.parking_brake = false;
                let (skill, _) = super::super::skill(super::super::BEST, seed, i);
                One {
                    name: format!("#{i} {trim}"),
                    car,
                    player: Player::new(i as PlayerId, mind.clone(), skill),
                    rescue: default(),
                    chases: None,
                    by: None,
                    rescues: 0,
                    cuts: 0,
                    touches: 0,
                    touched: -10.0,
                    rams: 0,
                    running: true,
                    still: false,
                    driven: None,
                    stood: 0.0,
                    longest: 0.0,
                    hits: 0,
                    wrecks: 0,
                    queued: 0.0,
                    queue: 0.0,
                    dead_ends: 0,
                    before: Vec::new(),
                    // (Where it starts doesn't count: a lot leads nowhere.)
                    in_dead_end: IN_IT,
                    caught_there: false,
                    offs: [0; 5],
                    met: -10.0,
                    moved: -10.0,
                    rammed: -10.0,
                    off: 0.0,
                    log: default(),
                }
            })
            .collect();
        // (`TAG_TRAFFIC`: so many cars round each.)
        let traffic = (std::env::var("TAG_TRAFFIC").ok())
            .map(|cars| Around::new(Bench::new(&terrain, cars.parse().unwrap(), seed)));
        Self {
            dead,
            traffic,
            terrain,
            spot,
            mind,
            all,
            time: 0.0,
            resets: true,
            steps: 0,
            thought: Vec::new(),
            minded: Vec::new(),
            in_line: 0.0,
            chasing: 0.0,
        }
    }

    /// Traffic round it, at most `cars` (`Bench::new`).
    pub fn among(&mut self, cars: usize, seed: u64) {
        self.traffic = Some(Around::new(Bench::new(&self.terrain, cars, seed)));
    }

    /// The traffic is only these cars (`Bench::only`).
    pub fn only(&mut self, cars: &[(Vec2, Vec2)]) {
        let mut bench = Bench::new(&self.terrain, 0, 0);
        bench.only(cars);
        let mut around = Around::new(bench);
        around.cars = around.bench.cars();
        self.traffic = Some(around);
    }

    /// The car `i` is a player's standing there.
    pub fn stands(&mut self, i: usize, (at, yaw): (Vec2, f32)) {
        let one = &mut self.all[i];
        one.still = true;
        one.car = Car::spawn_at(one.car.setup.clone(), &self.terrain, at.x, at.y, yaw);
    }

    /// The car `i` is there as the round begins.
    pub fn puts(&mut self, i: usize, (at, yaw): (Vec2, f32)) {
        self.stands(i, (at, yaw));
        self.all[i].still = false;
        self.all[i].car.parking_brake = false;
    }

    pub fn infect(&mut self, i: usize, by: Option<usize>) {
        self.all[i].chases = Some(self.time);
        self.all[i].caught_there = self.all[i].in_dead_end > 0.0;
        self.all[i].by = by;
        if let Some(by) = by
            && std::env::var("TAG_TRACE").is_ok()
        {
            println!(
                "TAG {:.1} s: {} by {}",
                self.time, self.all[i].name, self.all[by].name
            );
        }
    }

    /// A step of everyone; which touched each other.
    pub fn step(&mut self) -> Vec<(usize, usize)> {
        let started = Instant::now();
        let seen: Vec<Seen> = (self.all.iter().enumerate())
            .map(|(i, one)| Seen {
                id: i as PlayerId,
                chases: one.chases.is_some(),
                ai: !one.still && one.driven.is_none(),
                car: Other::of(&one.car.body, &one.car.setup.hull),
                height: one.car.body.position.y,
            })
            .collect();
        self.mind
            .lock()
            .unwrap()
            .see((seen.iter().zip(&self.all)).map(|(seen, one)| (*seen, &one.car.setup, 0.0)));
        self.minded.push(started.elapsed());
        let there = self.traffic.as_ref().map(Around::seen).unwrap_or_default();
        let mut inputs = Vec::new();
        for one in &mut self.all {
            if one.still {
                inputs.push(DriverInput {
                    brake: 1.0,
                    ..DriverInput::for_car(&one.car)
                });
                continue;
            }
            let at = one.car.body.position.xz();
            let near: Vec<Vehicle> = (there.iter())
                .filter(|there| there.car.at.distance(at) < NEAR)
                .copied()
                .collect();
            let sense = Sense {
                others: &[],
                traffic: &near,
                resets: self.resets,
                taken: one.rescue.has_car(),
                now: 0.0,
                terrain: None,
            };
            if let Some(driven) = &mut one.driven {
                inputs.push(driven(&mut one.car, &sense));
                continue;
            }
            let was = one.player.ramming;
            inputs.push(one.player.drive(&mut one.car, &sense));
            one.rams += u32::from(one.player.ramming && !was);
        }
        self.thought.push(started.elapsed());
        self.watch(&seen);
        for (one, input) in self.all.iter_mut().zip(inputs) {
            if one.car.pressed(&input).any(Button::Reset) && !one.rescue.busy() {
                let (at, yaw) = (self.spot)(one.car.body.position.xz());
                let rule = ResetRule::Spot(at, yaw);
                one.rescue.press(rule, &one.car, &self.terrain, self.steps);
                one.rescues += 1;
                if std::env::var("TAG_HITS").is_ok() {
                    println!(
                        "RESCUE {:.1} s: {} at {:.0} stood {:.0} s {}",
                        self.time,
                        one.name,
                        one.car.body.position.xz(),
                        one.stood,
                        one.player.roam.among_what(),
                    );
                }
            }
            let input = DriverInput {
                away: one.rescue.has_car(),
                ..input
            };
            one.car.drive(&input, STEP);
            let air = crate::sim::Air::CLEAR;
            crate::sim::step_car_in(&mut one.car, &self.terrain, None, air, STEP);
        }
        let mut touched = Vec::new();
        for i in 0..self.all.len() {
            for j in i + 1..self.all.len() {
                let (a, b) = self.all.split_at_mut(j);
                let (a, b) = (&mut a[i], &mut b[0]);
                if a.rescue.has_car() || b.rescue.has_car() {
                    continue;
                }
                if crate::sim::collide_cars(&mut a.car, &mut b.car, STEP) {
                    (a.met, b.met) = (self.time, self.time);
                    touched.push((i, j));
                }
            }
        }
        self.among_traffic();
        for one in &mut self.all {
            fly(&mut one.rescue, &mut one.car, &self.terrain, STEP);
            assert!(one.car.body.position.is_finite(), "{} blew up", one.name);
        }
        self.time += STEP;
        self.steps += 1;
        touched
    }

    /// The cars and the traffic touch as on the server, and the traffic drives on.
    fn among_traffic(&mut self) {
        let Some(around) = &mut self.traffic else {
            return;
        };
        let time = self.time;
        for (i, one) in self.all.iter_mut().enumerate() {
            let taken = one.rescue.has_car();
            let near: Vec<&There> = (around.cars.iter())
                .filter(|there| {
                    !taken && there.body.position.distance(one.car.body.position) < 25.0
                })
                .collect();
            if std::env::var("TAG_HITS").is_ok() && self.steps.is_multiple_of(30) {
                if one.log.len() > 12 {
                    one.log.pop_front();
                }
                one.log.push_back(format!(
                    "    {time:.1} {:.0} v {:.1} brake {:.1} steer {:.1}{} {}",
                    one.car.body.position.xz(),
                    one.car.forward_speed(),
                    one.car.controls.brake,
                    one.car.controls.steer,
                    if one.player.ramming { " RAM" } else { "" },
                    one.player.roam.among_what(),
                ));
            }
            let ran = one.car.drivetrain.running;
            let before = one.car.body.velocity.length();
            let mut touched = Vec::new();
            crate::sim::push_off(
                &mut one.car,
                near.iter().map(|there| (&there.body, &there.hull)),
                STEP,
                |_, k, _, _| touched.push(k),
            );
            for k in touched {
                let there = near[k];
                let last = around.hits.insert((i, there.id), time);
                let new = last.is_none_or(|last| time - last > 2.0);
                let new = new && before > 1.0;
                one.hits += u32::from(new);
                let cut = ran && !one.car.drivetrain.running;
                one.wrecks += u32::from(cut);
                if (new || cut) && std::env::var("TAG_HITS").is_ok() {
                    let log: Vec<String> = one.log.drain(..).collect();
                    let log = log.join("\n");
                    let theirs = there.body.velocity;
                    println!(
                        "{log}\nHIT{} {time:.1} s {} at {:.0} going {before:.1} m/s, the other at {:.0} {} \
                         {:.1} m/s ({:.1} along it){}",
                        if cut { " CUT" } else { "" },
                        one.name,
                        one.car.body.position.xz(),
                        there.body.position.xz(),
                        if there.drives { "driving" } else { "wreck" },
                        theirs.length(),
                        theirs.dot(one.car.body.rotation * Vec3::NEG_Z),
                        if one.player.roam.moves() {
                            " by moves"
                        } else {
                            ""
                        },
                    );
                }
            }
            // Behind some of it, standing though it wants on.
            let forward = (one.car.body.rotation * Vec3::NEG_Z).xz();
            let behind = near.iter().any(|there| {
                let to = (there.body.position - one.car.body.position).xz();
                to.length() < 16.0 && to.dot(forward) > 0.7 * to.length()
            });
            let stands = one.car.body.velocity.length() < 0.5 && one.stood > 0.0;
            one.queued = if behind && stands {
                one.queued + STEP
            } else {
                0.0
            };
            one.queue = one.queue.max(one.queued);
        }
        // Those driving held by a standing AI car.
        for there in &around.cars {
            let forward = (there.body.rotation * Vec3::NEG_Z).xz();
            let by = self.all.iter().position(|one| {
                let to = (one.car.body.position - there.body.position).xz();
                one.car.body.velocity.length() < 0.5
                    && to.length() < 16.0
                    && to.dot(forward) > 0.7 * to.length()
            });
            let held = around.held.entry(there.id).or_default();
            *held = match by {
                Some(_) if there.drives && there.body.velocity.length() < 0.3 => *held + STEP,
                _ => 0.0,
            };
            if let Some(one) = by.map(|by| &self.all[by])
                && std::env::var("TAG_HITS").is_ok()
                && *held > 1.0
                && (*held / 10.0).floor() > ((*held - STEP) / 10.0).floor()
            {
                println!(
                    "HELD {} for {held:.0} s at {:.0} by {} at {:.0}, engine {}, stood {:.0} s {}",
                    there.id,
                    there.body.position.xz(),
                    one.car.setup.name,
                    one.car.body.position.xz(),
                    one.car.drivetrain.running,
                    one.stood,
                    one.player.roam.among_what(),
                );
            }
            around.longest = around.longest.max(*held);
        }
        let players: Vec<_> = (self.all.iter())
            .map(|one| (one.car.body.clone(), one.car.setup.hull))
            .collect();
        around.bench.step(&players);
        around.cars = around.bench.cars();
    }

    /// What goes on, for the numbers.
    fn watch(&mut self, seen: &[Seen]) {
        let trace = std::env::var("TAG_TRACE")
            .ok()
            .and_then(|every| every.parse().ok());
        let (time, steps) = (self.time, self.steps);
        let chasers: Vec<Vec2> = (seen.iter())
            .filter(|seen| seen.chases)
            .map(|seen| seen.car.at)
            .collect();
        let net = self.mind.lock().unwrap().ground.net.clone();
        for one in &mut self.all {
            one.watched(&net, &self.dead, &chasers, time);
            let p = one.car.body.position;
            one.cuts += u32::from(one.running && !one.car.drivetrain.running);
            one.running = one.car.drivetrain.running;
            let hull = one.car.setup.hull.placed(p, one.car.body.rotation);
            let mut contacts = Vec::new();
            self.terrain.obstacles.contacts(&hull, &mut contacts);
            if !contacts.is_empty() && !one.rescue.has_car() {
                one.touches += u32::from(time - one.touched > 1.0);
                one.touched = time;
            }
            let wants = !one.player.roam.arrived() && one.player.plan().is_some();
            if wants && one.car.body.velocity.length() < 0.5 {
                one.stood += STEP;
                one.longest = one.longest.max(one.stood);
            } else {
                one.stood = 0.0;
            }
            if let Some(every) = trace.filter(|&every: &u64| every > 0)
                && steps.is_multiple_of(every)
            {
                println!(
                    "{time:.1} {}{} ({:.0}, {:.0}) v {:.1} {}{:?} left {:?}, on {:?}, throttle {:.2} brake \
                     {:.2} steer {:.2} gear {} running {} wheels {:.1?}, {}{}",
                    one.name,
                    if one.chases.is_some() { " AFTER" } else { "" },
                    p.x,
                    p.z,
                    one.car.forward_speed(),
                    if one.player.ramming { "RAM " } else { "" },
                    one.player.plan().map(|plan| match plan {
                        Plan::Flee(legs) => format!("flee {} legs", legs.len()),
                        Plan::Escape { legs, calm } => format!(
                            "escape {} legs{}{}",
                            legs.len(),
                            if *calm { ", calm" } else { "" },
                            if one.player.boxed.at_it() {
                                ", OUT"
                            } else {
                                ""
                            },
                        ),
                        Plan::Stand(at) => format!("stand {at:.0}"),
                        Plan::Chase { whom, by } => format!("after #{whom} by {by:.0}"),
                        Plan::Press { by, station, .. } => format!("{station:?} by {by:.0}"),
                    }),
                    one.player.roam.time_left(),
                    one.player.roam.on(),
                    one.car.controls.throttle,
                    one.car.controls.brake,
                    one.car.controls.steer,
                    one.car.drivetrain.selected_gear(),
                    one.car.drivetrain.running,
                    one.car.corners.iter().map(|c| c.omega).collect::<Vec<_>>(),
                    super::super::roam::tests::doing_of(&one.player.roam, p.xz()),
                    match one.player.plan() {
                        Some(Plan::Escape { legs, .. }) =>
                            (legs.iter().take(4)).fold(String::from(", by"), |all, leg| format!(
                                "{all} {}{}",
                                leg.stretch,
                                if leg.forward { "+" } else { "-" }
                            )),
                        _ => String::new(),
                    },
                );
            }
        }
        for (i, one) in self.all.iter().enumerate() {
            let Some(Plan::Chase { whom, .. } | Plan::Press { whom, .. }) = one.player.plan()
            else {
                continue;
            };
            self.chasing += STEP;
            let mine = &seen[i].car;
            let behind = (self.all.iter().zip(seen)).any(|(other, theirs)| {
                let there = theirs.car.at - mine.at;
                matches!(other.player.plan(), Some(Plan::Chase { whom: w, .. } | Plan::Press { whom: w, .. }) if w == whom)
                    && theirs.id != seen[i].id
                    && there.length() < 30.0
                    && there.dot(mine.forward) > 0.8 * there.length()
                    && theirs.car.forward.dot(mine.forward) > 0.8
            });
            self.in_line += if behind { STEP } else { 0.0 };
        }
    }
}

impl One {
    fn watched(&mut self, net: &Net, dead: &[bool], chasers: &[Vec2], time: f32) {
        let p = self.car.body.position;
        let at = p.xz();
        if self.rescue.has_car() || self.still {
            return;
        }
        let near = (chasers.iter())
            .map(|chaser| chaser.distance(at))
            .fold(f32::INFINITY, f32::min);
        // (On the road it's nearest: on both at a junction's mouth, it isn't in there yet.)
        let mut roads = (net.near(at, 9.0).into_iter())
            .filter(|b| b.off < b.width / 2.0 + 1.0 && net.is_at(b.on, p.y))
            .peekable();
        let inside = roads.peek().is_some() && roads.all(|b| dead[b.on.stretch as usize]);
        let was = self.in_dead_end;
        if self.chases.is_none() && inside {
            self.in_dead_end += STEP;
        } else if roads.peek().is_some()
            || net
                .near(at, 9.0)
                .iter()
                .any(|b| !dead[b.on.stretch as usize])
        {
            self.in_dead_end = 0.0;
        }
        if was < IN_IT && self.in_dead_end >= IN_IT && near < HUNTED {
            self.dead_ends += 1;
            if std::env::var("TAG_DEAD").is_ok() {
                println!(
                    "DEAD END {time:.1} s: {} at {at:.0}, the chaser {near:.0} m off, on {:?}, {:?}",
                    self.name,
                    self.player.roam.on(),
                    self.player.plan()
                );
            }
        }
        if self.driven.is_some() {
            return;
        }
        if self.player.roam.moves() {
            self.moved = time;
        }
        if self.player.ramming || self.player.boxed.at_it() {
            self.rammed = time;
        }
        let Some((past, aimed, bend, offset, off)) = off_track(&self.player.roam, at) else {
            return;
        };
        if std::env::var("TAG_OFF").is_ok() {
            let car = &self.car;
            self.before.push(format!(
                "    {time:.2} {at:.1} v {:.1} aimed {aimed:.1} k {bend:.3} past {past:.2} offset {offset:.2} side {:.1} turn {:.2} \
                 steer {:.2} gas {:.2} brake {:.2} off its line {off:.2} on {:?}",
                car.forward_speed(),
                car.body.velocity.dot(car.body.rotation * Vec3::X),
                car.body.angular_velocity.y,
                car.controls.steer,
                car.controls.throttle,
                car.controls.brake,
                net.terrain.ground(at.x, at.y, p.y + 0.5).surface,
            ));
            if self.before.len() > 240 {
                self.before.remove(0);
            }
        }
        // (Past the edge of a road that narrows ahead, but on its line: that's no leaving it.)
        if past < 0.5 || (off - offset).abs() < 0.5 {
            self.off = (self.off - STEP).max(0.0);
            return;
        }
        if self.off <= 0.0 {
            let why = match () {
                _ if time - self.met < 2.0 => 0,
                _ if time - self.rammed < 2.0 => 1,
                _ if time - self.moved < 2.5 => 2,
                _ if offset.abs() > 0.7 => 3,
                _ => 4,
            };
            self.offs[why] += 1;
            if why == 4 {
                (self.before.iter().step_by(24)).for_each(|line| println!("{line}"));
            }
            if std::env::var("TAG_OFF").is_ok() {
                println!(
                    "OFF {time:.1} s: {} {} at {at:.0} v {:.1} aimed {aimed:.1} k {bend:.3} offset {offset:.1}, moves {:.1} s ago, touched {:.1} s ago",
                    self.name,
                    WHY_OFF[why],
                    self.car.forward_speed(),
                    time - self.moved,
                    time - self.touched,
                );
            }
        }
        self.off = 1.0;
    }
}

/// What went on in a round, in a line.
pub fn summary(game: &Field) -> String {
    let sum = |of: fn(&One) -> u32| game.all.iter().map(of).sum::<u32>();
    let mut thought = game.thought.clone();
    thought.sort();
    let longest = (game.all.iter())
        .max_by(|a, b| a.longest.total_cmp(&b.longest))
        .unwrap();
    let traffic = game.traffic.as_ref().map_or(String::new(), |around| {
        let queue = (game.all.iter()).map(|one| one.queue).fold(0.0, f32::max);
        format!(
            "hits {}, wrecks {}, queue {queue:.0} s, holding {:.0} s, traffic {}, ",
            sum(|one| one.hits),
            sum(|one| one.wrecks),
            around.longest,
            around.cars.len(),
        )
    });
    let offs = [0, 1, 2, 3, 4].map(|k| game.all.iter().map(|one| one.offs[k]).sum::<u32>());
    format!(
        "{traffic}dead ends {}, caught there {}, off the road {offs:?}, stuck {}, rescues {}, cuts {}, touches {}, rams {}, stood {:.0} s ({}), \
         in line {:.0} of {:.0} s, thinking median {:?}, 99 % {:?}, the mind's most \
         {:?}",
        sum(|one| one.dead_ends),
        sum(|one| u32::from(one.caught_there)),
        game.all
            .iter()
            .map(|one| one.player.roam.stuck)
            .sum::<u32>(),
        sum(|one| one.rescues),
        sum(|one| one.cuts),
        sum(|one| one.touches),
        sum(|one| one.rams),
        longest.longest,
        longest.name,
        game.in_line,
        game.chasing,
        thought[thought.len() / 2],
        thought[thought.len() * 99 / 100],
        game.minded.iter().max().unwrap(),
    )
}

/// Standing where a traffic car can't get past, it goes on to stand where one can; not at once, nor
/// for one that doesn't wait for it.
#[test]
fn standing_in_the_way_it_goes_on() {
    let (terrain, net) = gerach();
    let narrow = place(&net, &mut Dice(3), |on, road| {
        let wide = |beside: &super::super::net::Beside| {
            let length = net.graph.stretches[beside.on.stretch as usize].length();
            beside.width > 5.5 && net.core(beside.on.stretch) && length > 80.0
        };
        road.width < 4.0
            && road.for_cars()
            && net.core(on.stretch)
            && net.near(net.point(on), 100.0).iter().any(wide)
    });
    let at = net.point(narrow);
    let way = net.graph.stretches[narrow.stretch as usize].way(narrow.s);
    let yaw = crate::maths::atan2(-way.x, -way.y);
    let car = Car::spawn_at(CarSetup::named("vireo.2-0"), &terrain, at.x, at.y, yaw);
    let rule = Rule::Hunt {
        tag: true,
        head_start: 0.0,
    };
    let mind = Mind::new(Ground::of(net.clone()), Desk::here(), rule, 1);
    let mut player = Player::new(0, Arc::new(Mutex::new(mind)), 1.0);
    let there = |speed: f32| Vehicle {
        car: Other {
            at: at - way * 8.0,
            velocity: way * speed,
            forward: way,
            half_length: 2.2,
            half_width: 0.9,
        },
        height: car.body.position.y,
        signals: [false; 2],
    };
    let mut stands = |traffic: Vec<Vehicle>, time: f32| {
        player.traffic = traffic;
        (0..(time / STEP) as u32)
            .map(|_| player.out_of_the_way(&car, at))
            .last()
            .unwrap()
    };
    assert_eq!(stands(vec![], 20.0), at);
    assert_eq!(stands(vec![there(5.0)], 20.0), at);
    assert_eq!(stands(vec![there(0.0)], 4.0), at);
    let to = stands(vec![there(0.0)], 4.0);
    assert!(to.distance(at) > 15.0, "to {to:.0} from {at:.0}");
    let beside = net.near(to, 10.0);
    assert!(
        beside.iter().any(|beside| beside.width >= 5.0),
        "{beside:?}"
    );
    // (It stays with that.)
    assert_eq!(stands(vec![], 20.0), to);
}
