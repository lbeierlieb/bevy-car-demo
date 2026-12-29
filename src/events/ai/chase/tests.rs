//! Rounds with only AI cars, driven as the server does.

use std::time::{Duration, Instant};

use super::*;
use crate::car::{Button, ResetRule};
use crate::heli::rescue::{Rescue, fly};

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
}

/// What drives a car that's no AI car of the round's.
pub type Driven = Box<dyn FnMut(&mut Car, &Sense) -> DriverInput + Send>;

/// Where a car goes on R from a place.
pub type Spot = Box<dyn Fn(Vec2) -> (Vec2, f32) + Send>;

/// The cars of a round.
pub struct Field {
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
        let mind = Arc::new(Mutex::new(Mind::new(ground, desk, rule)));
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
                }
            })
            .collect();
        Self {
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
        let mut inputs = Vec::new();
        for one in &mut self.all {
            if one.still {
                inputs.push(DriverInput {
                    brake: 1.0,
                    ..DriverInput::for_car(&one.car)
                });
                continue;
            }
            let sense = Sense {
                others: &[],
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
                    touched.push((i, j));
                }
            }
        }
        for one in &mut self.all {
            fly(&mut one.rescue, &mut one.car, &self.terrain, STEP);
            assert!(one.car.body.position.is_finite(), "{} blew up", one.name);
        }
        self.time += STEP;
        self.steps += 1;
        touched
    }

    /// What goes on, for the numbers.
    fn watch(&mut self, seen: &[Seen]) {
        let trace = std::env::var("TAG_TRACE")
            .ok()
            .and_then(|every| every.parse().ok());
        let (time, steps) = (self.time, self.steps);
        for one in &mut self.all {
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

/// What went on in a round, in a line.
pub fn summary(game: &Field) -> String {
    let sum = |of: fn(&One) -> u32| game.all.iter().map(of).sum::<u32>();
    let mut thought = game.thought.clone();
    thought.sort();
    let longest = (game.all.iter())
        .max_by(|a, b| a.longest.total_cmp(&b.longest))
        .unwrap();
    format!(
        "stuck {}, rescues {}, cuts {}, touches {}, rams {}, stood {:.0} s ({}), \
         in line {:.0} of {:.0} s, thinking median {:?}, 99 % {:?}, the mind's most \
         {:?}",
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
