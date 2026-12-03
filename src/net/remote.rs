//! Other cars driven on here ("physics-based prediction", the graphics setting "Other
//! cars"): instead of carrying a car on from its latest state by dead reckoning
//! (`client::predict`), the game simulates the nearest few itself, as it does its own:
//! a car built as the server says (`ToClient::Built`; its engine's maps shipped, cached
//! or sent, never baked here), loaded with its whole state (`protocol::Whole`, a few
//! times a second) and driven on from there, step by step, with the input it was last
//! driven with held, to the time it's drawn as of. So between states its body moves on
//! its springs and its wheels over the ground as the server's car's do.
//!
//! It's only a view. The server stays in charge: every whole state that our copy isn't
//! at (`AGREES`) is taken up, and what's drawn closes on it (`client::Drawn`). Our own
//! car still meets the car where dead reckoning has it (`RemoteCar::body`), as the
//! prediction of our car expects; the copy runs into nothing (the server's car does, and
//! its next state shows it). A car is carried on by dead reckoning as before while it
//! isn't watched (`ToServer::Watch`: the nearest `NEAREST` within `RANGE` that show a
//! name, the only ones a server sends whole), has no whole state yet or none lately, its
//! engine's maps aren't here, or the server has it (a rescue).

use std::collections::VecDeque;
use std::time::Duration;

use bevy::platform::time::Instant;
use bevy::prelude::*;

use super::protocol::{CarState, Whole};
use crate::car::{Car, DriverInput};
use crate::looks::Motion;
use crate::physics::engine::maps::EngineMaps;
use crate::sim::{STEP, step_car};
use crate::spec::CarSpec;
use crate::terrain::Terrain;

/// How many of the nearest cars are driven on here (0: none, all dead reckoned). Set
/// from the graphics settings (`Graphics::other_cars`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrivenHere(pub usize);

/// How many cars the setting drives on here, and within how far of ours (m; the server
/// sends whole states a little further).
pub const NEAREST: usize = 6;
pub const RANGE: f32 = 120.0;
/// A car already watched counts as this much nearer than it is (so two cars about as far
/// don't take turns).
pub const KEEPS: f32 = 0.8;
/// A copy is driven on at most this far past the latest whole state (s; as dead
/// reckoning's `PREDICT`): past it, dead reckoning from the car's latest state.
const MOST_AHEAD: f64 = 0.8;
/// A copy within this of the server's car at a whole state's time (m, m/s) goes on as it
/// is (only the input is taken up): loading the state would mean driving the steps since
/// again.
const AGREES: (f32, f32) = (0.03, 0.2);
/// A copy that agreed is loaded all the same once its last load is this old (s): what
/// doesn't show in where it is (the gear a driver shifted into: presses aren't held) is
/// taken up then.
const LOAD_EVERY: f64 = 0.5;
/// A copy further than this from a state of the server's car (m) isn't nudged to it
/// (`Sim::correct`): the next whole state puts it right.
const MOST_NUDGE: f32 = 1.0;
/// Steps of a copy's way kept (for `AGREES`, and for measuring how far off it was).
const TRAIL: usize = 128;

/// What driving other cars on cost and how it went, since it was last logged.
#[derive(Resource, Default)]
pub struct Cost {
    pub since: f64,
    /// Steps driven, the time they took, and the most cars driven in a frame.
    pub steps: usize,
    pub time: Duration,
    pub cars: usize,
    /// Whole states loaded, and ones the copy agreed with.
    pub loaded: usize,
    pub agreed: usize,
    /// Since the game started: steps driven, the time they took, whole states loaded and
    /// agreed with.
    pub all: (usize, Duration, usize, usize),
}

/// A copy of a remote car, driven on here.
pub(super) struct Sim {
    car: Car,
    /// As of when the car is (the server's clock), once a whole state is loaded.
    time: Option<f64>,
    /// The latest whole state's time, and the input held since.
    heard: f64,
    loaded: f64,
    input: DriverInput,
    /// Where it was and how fast, by time, the latest last.
    trail: VecDeque<(f64, Vec3, Vec3)>,
    /// A whole state was loaded since it was last driven on (`Driven::jumped`).
    jumped: bool,
}

/// Where a copy is at some time: its chassis frame, velocities and what moves on it.
pub(super) struct Driven {
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub motion: Motion,
    /// It isn't where it would be had it only driven on: a whole state was loaded.
    pub jumped: bool,
}

impl Sim {
    /// A copy of a car built as `spec`, with its engine's `maps`.
    pub fn new(spec: &CarSpec, maps: EngineMaps) -> Self {
        Self {
            car: Car::new(0, spec.setup_with(maps), Vec3::ZERO, Quat::IDENTITY),
            time: None,
            heard: f64::NEG_INFINITY,
            loaded: f64::NEG_INFINITY,
            input: DriverInput::default(),
            trail: VecDeque::new(),
            jumped: false,
        }
    }

    /// Where the copy was at `time` and how fast, if it was driven through then.
    pub fn was(&self, time: f64) -> Option<(Vec3, Vec3)> {
        (self.trail.iter().rev())
            .find(|(at, ..)| (at - time).abs() < f64::from(STEP) / 2.0)
            .map(|&(_, position, velocity)| (position, velocity))
    }

    /// Takes up the server's `whole` state: loaded, unless the copy was where the server's
    /// car was then (`state`, its state of that time). False if it doesn't load (built
    /// otherwise by now).
    pub fn take(&mut self, whole: &Whole, state: Option<&CarState>, cost: &mut Cost) -> bool {
        if whole.time <= self.heard {
            return true;
        }
        self.heard = whole.time;
        self.input = whole.input.held();
        let fresh = whole.time - self.loaded < LOAD_EVERY;
        let agrees = self.was(whole.time).zip(state).is_some_and(|(was, state)| {
            was.0.distance(state.position) < AGREES.0 && was.1.distance(state.velocity) < AGREES.1
        });
        let agrees = agrees && fresh;
        if agrees {
            cost.agreed += 1;
            cost.all.3 += 1;
            return true;
        }
        if !crate::snapshot::load(&mut self.car, &whole.state) {
            return false;
        }
        cost.loaded += 1;
        cost.all.2 += 1;
        self.jumped = true;
        self.loaded = whole.time;
        self.time = Some(whole.time);
        self.trail.clear();
        self.note(whole.time);
        true
    }

    /// Nudges the copy along the ground by how far it was from the server's car at a
    /// `state`'s time (they come more often than whole states, and where the driver did
    /// something else than the input held, the copy drifts off between those): its place
    /// now, and its way since, so that the same isn't made up for twice.
    pub fn correct(&mut self, state: &CarState) {
        let Some((was, _)) = self.was(state.time) else {
            return;
        };
        // (Not its velocity: the tires answer a car pushed sideways, and it rolls.)
        let off = Vec3::new(state.position.x - was.x, 0.0, state.position.z - was.z);
        if off.length() > MOST_NUDGE {
            return;
        }
        for (_, position, _) in &mut self.trail {
            *position += off;
        }
        self.car.body.position += off;
    }

    fn note(&mut self, time: f64) {
        let body = &self.car.body;
        self.trail.push_back((time, body.position, body.velocity));
        while self.trail.len() > TRAIL {
            self.trail.pop_front();
        }
    }

    /// Drives the copy on to `time` (the server's clock) and says where it is then; none
    /// before a whole state came, or too long after the latest.
    pub fn drive_to(&mut self, time: f64, terrain: &Terrain, cost: &mut Cost) -> Option<Driven> {
        let mut at = self.time?;
        if time - self.heard > MOST_AHEAD || time < at - MOST_AHEAD {
            return None;
        }
        let started = Instant::now();
        let mut steps = 0;
        while time - at >= f64::from(STEP) {
            self.car.drive(&self.input, STEP);
            step_car(&mut self.car, terrain, STEP);
            at += f64::from(STEP);
            self.note(at);
            steps += 1;
        }
        if steps > 0 {
            let took = started.elapsed();
            cost.steps += steps;
            cost.time += took;
            cost.all.0 += steps;
            cost.all.1 += took;
        }
        self.time = Some(at);
        // The rest of the way (less than a step; back, if it's drawn as of before where
        // it is), as it moves.
        let rest = (time - at) as f32;
        let body = &self.car.body;
        Some(Driven {
            position: body.position + body.velocity * rest,
            rotation: (Quat::from_scaled_axis(body.angular_velocity * rest) * body.rotation)
                .normalize(),
            velocity: body.velocity,
            angular_velocity: body.angular_velocity,
            motion: Motion::of(&self.car),
            jumped: std::mem::take(&mut self.jumped),
        })
    }
}

/// Logs what driving other cars on cost, every `every` seconds.
pub(super) fn log(cost: &mut Cost, now: f64, every: f64) {
    if now - cost.since < every {
        return;
    }
    if cost.steps > 0 {
        info!(
            "Last {every} s: drove up to {} other cars on here, {} steps at {:.0} µs each \
             ({:.1} % of a core); {} whole states loaded, {} agreed with",
            cost.cars,
            cost.steps,
            cost.time.as_secs_f64() * 1e6 / cost.steps as f64,
            cost.time.as_secs_f64() / (now - cost.since) * 100.0,
            cost.loaded,
            cost.agreed
        );
    }
    *cost = Cost {
        since: now,
        all: cost.all,
        ..default()
    };
}
