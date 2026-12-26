//! Each player's car as the server drives it, from the inputs the player sends: the
//! server is in charge of it. Ten times a second the player is sent its state
//! (`ToClient::Yours`); their game drives the car too, at once, and takes the server's
//! state up where it differs (see `predict`). Everyone else sees the server's car.
//!
//! The cars run on the server's clock, one step per server step (`Tick`), all at once. A
//! player's steps are numbered by their game: the car is driven through step
//! `tick + offset`, the offset set when their inputs first come so that they come `MARGIN`
//! steps before they're needed, moved back at once by however late they came, and on
//! slowly when they come much too early (the steps it moves past driven all the same,
//! never skipped). Inputs read after a stall of the server's own don't move it (see
//! `take_inputs`). How early they come is told back to the player
//! (`ToClient::Pace`), whose game then runs its clock a little faster or slower to keep
//! them coming just in time. An input that isn't there in time is guessed (the one
//! before); the presses in it, if it comes after all, count in the next step (they're
//! counters, `car::Counters`: none is lost, and a step driven again when the offset
//! moves back counts none again).
//!
//! The server alone puts the car anywhere: it starts every car built (on joining, from a
//! shop's work, out of the garage) where the game's rules say (`anchor`: the spot by the
//! spawn, where the car it replaces was, a garage park's marker), at rest and in the condition it's
//! to be in, and moves it where they say (`put`: to an event's spots, onto the grid, back
//! after a round); it fills it up at a gas station when the player asks (`fill`). Each time
//! it tells the player's game, which takes the state up whatever it had
//! (`ToClient::Yours::moved`). Nothing else the player's game does to its car counts.
//! A car whose simulation blew up is the server's to put right too (`recover`).
//!
//! At a dyno the player's game asks for runs (`dyno`), and the car, where it stands, is
//! stepped on the rollers instead of on the road (`roll`; see `dyno::rollers`): what a run
//! wears and burns is the server's car's. It tells the game the state the run started
//! from, which runs its copy on from it alike to show it, and the car after the run as a
//! move.
//!
//! A car built of an engine whose maps don't come with the game, nor were baked before,
//! waits for the server to bake them (`bakes`; seconds). Meanwhile a car that's already driving goes
//! on as it was (`pending`), and the player is told the new one once it's built
//! (`take_switched`); the maps are kept by their fingerprint and given to games that ask.

use crate::maths;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use super::bakes::{BakedMaps, Ticket};
use super::protocol::{RocketState, Yours};
use super::steps_after;
use crate::car::{Button, Car, DriverInput, ResetRule, Taken, heading};
use crate::dyno::rollers::{self, DynoAsk, DynoSaid, Hold, Rollers, Stage, Strapped};
use crate::heli::HeliPose;
use crate::heli::rescue::{Rescue, fly};
use crate::items::Item;
use crate::physics::collision::{Obb, Obstacles};
use crate::physics::engine::maps::{EngineMaps, fingerprint};
use crate::physics::fuel::Grade;
use crate::physics::rigid_body::RigidBody;
use crate::saved::{self, Condition};
use crate::sim::{Air, STEP, slipstream, step_car_in};
use crate::snapshot;
use crate::spec::CarSpec;
use crate::terrain::Terrain;
use crate::travel::flight::Trip;

/// Inputs kept after they're driven, for the guesses of the steps after them (steps).
const KEPT: u32 = 240;
/// How many steps before they're needed a player's inputs should come: enough for the
/// way's jitter and the server's frames (two steps each), little enough not to delay the
/// car much once the server's in charge.
pub const MARGIN: i32 = 4;
/// Inputs coming this many steps late, or this many early, set the offset afresh (a game
/// that stalled, or a clock that ran away).
const TOO_LATE: i32 = 120;
const TOO_EARLY: i32 = 240;
/// Inputs coming late move the offset at once, for them to come `MARGIN` early (a game
/// whose frames are long sends many steps at once, wifi delivers in bursts). Every this
/// many server steps, if they came more than `SLACK` earlier than `MARGIN` at the least,
/// the offset moves back a `SHRINK`th of that (the way got quicker; slowly, since bursts
/// come and go: taken back at once, the next burst came late, and the user's friend's
/// steps were 70 % guessed). The steps it moves past are driven all the same, `CATCH_UP`
/// more a server step (`step`): skipped, the car fell behind its numbering, and the
/// player's game pulled its car back by as much.
const WINDOW: i32 = 120;
const SLACK: i32 = 12;
const SHRINK: i32 = 4;
const CATCH_UP: i32 = 1;
/// Without any input for this many steps, the player isn't driving the car (`Shadow::car`
/// is none: a game that stopped sending them); without any for `HOLD` steps, it's driven as if
/// nobody's at the wheel (until then, as with the last input: wifi pauses for a few tenths
/// of a second, and the car braked hard each time).
const SILENT: u32 = 30;
const HOLD: u32 = 120;
/// The car's state goes to its player after every step whose number is a multiple of
/// this (ten times a second).
const YOURS_STEPS: u32 = 12;
/// How often each car's report is logged (s).
const REPORT: f64 = 10.0;
/// What the player's game shows while the rescue helicopter has their car (the first line
/// large).
const RESCUED: &str = "⚠ You are being rescued ⚠\nPlease do not resist!";
/// Quick travel is refused for a car moving faster than this (m/s).
pub const TRAVEL_STOPPED: f32 = 1.0;
/// Why quick travel was refused (`Shadow::travel`).
const TRAVEL_MOVING: &str = "Stop the car first.";
const TRAVEL_BUSY: &str = "The server has your car already.";
/// The notice's second line while the rocket holds for the map round the point.
const WAITING: &str = "Waiting for the ground below";
const TRAVEL_NO_CAR: &str = "You have no car to fly.";
const TRAVEL_SHOP: &str = "Not from inside a shop.";

/// The server's simulation step, counted.
#[derive(Resource, Default)]
pub struct Tick(pub u32);

/// A player's car as the server drives it.
#[derive(Default)]
pub struct Shadow {
    /// What the car is built of, as the player last said.
    spec: Option<CarSpec>,
    /// What it's to be built of once its engine's maps are baked (the car driving on as
    /// `spec` meanwhile), and whether it was built so since the player was last told.
    pending: Option<Pending>,
    switched: bool,
    /// Its engine's maps being baked (`BakedMaps`), there when done; and who they're counted for
    /// (`Peer::counted`; none: nobody's asked for them).
    baking: Option<Ticket>,
    pub counted: Option<String>,
    /// The car (none until it's started), and the last step it was driven through.
    car: Option<Car>,
    done: u32,
    /// When the server step that drove it through `done` ended (the server's clock, s).
    time: f64,
    /// A car of the spec built, not started yet (waiting for its first inputs, or for where
    /// it's to go).
    built: Option<Car>,
    /// The player's step driven at server step 0 (wrapping): step `tick + offset` is
    /// driven at `tick`. None until their inputs come.
    offset: Option<u32>,
    /// Inputs by step: the ones to come and the last `KEPT` driven (with the guesses for
    /// the ones that didn't come in time, until they do).
    inputs: BTreeMap<u32, DriverInput>,
    /// The latest step an input came for.
    latest: Option<u32>,
    /// The offset was set afresh: the car goes on from the step it now says, the steps
    /// between not driven.
    renumbered: bool,
    /// When the step under way began (between `step` and `finish_step`).
    started: Option<Instant>,
    /// The car's state when it was last checked (`recover`), and a buffer for the check.
    sound: Vec<u8>,
    checked: Vec<u8>,
    /// How early their inputs came lately: the least, in steps (for `ToClient::Pace`).
    early: Option<i32>,
    /// The server step the window for moving the offset began at, and how early the
    /// inputs came in it at the least.
    window: Option<(u32, i32)>,
    /// The car's latest state to send the player.
    yours: Option<Yours>,
    /// How many times the server started or moved the car.
    moved: u32,
    /// Where a car built goes when it's started: where the server put it (or the car it
    /// replaces was); or the state the player's game put it in (`put_state`).
    anchor: Option<Spot>,
    put: Option<Vec<u8>>,
    /// The player's own car while they drive one lent for an event's round (the player's
    /// game can't change the lent one's build meanwhile).
    own: Option<Own>,
    /// What R does with the car (the player's round's rules), and the rescue under way.
    pub rule: ResetRule,
    /// What the car runs into besides the map's houses and trees: the barriers of the
    /// race its player is in while it runs (set every step, `server::step_shadows`).
    pub barriers: Option<std::sync::Arc<Obstacles>>,
    /// The weather of its player's world as the step starts (set every step,
    /// `server::step_shadows`): the car is kept in it (`Car::climate`), set again (as a
    /// move) only when it strays (`Climate::strays`: another world's weather, or its clock
    /// off), so the game's prediction steps through it too.
    pub climate: Option<crate::weather::Climate>,
    rescue: Rescue,
    /// A quick travel's rocket under way: its flight, the name of the place it flies to,
    /// and how fast its clock runs (1 but in shots, `Server::trip_pace`).
    trip: Option<(Trip, String, f32)>,
    /// Whether the player was last told the server has their car.
    taken: bool,
    /// The server holds the car while its player watches another (`hold`).
    held: bool,
    /// Whether the car may be refuelled (stopped at a gas station).
    pub refuel: bool,
    /// Whether the car may run on a dyno (stopped at one).
    pub at_dyno: bool,
    /// A run asked for (the pull, or a hold) that starts with the next step the car is
    /// there for (works asked just before may be building it anew); the run under way,
    /// with what strapping the car down changed; and what's to be said to the player.
    wanted: Option<Option<Hold>>,
    run: Option<(Rollers, Strapped)>,
    said: Vec<DynoSaid>,
    /// The condition the car built is to be in once it's started (a saved car's, one
    /// changed at a shop).
    condition: Option<Condition>,
    report: Report,
    /// An AI driver's car: driven by inputs given each step (`drive_now`), started as soon
    /// as it's built and somewhere, never sent to anyone as theirs.
    direct: bool,
    /// The player in a shop's scene, by their latest input that came (not a guess): the
    /// engine is switched off (`Car::in_scene`), as their game does.
    scene: bool,
}

/// A change of a player's car that waits for its engine's maps.
struct Pending {
    spec: CarSpec,
    since: Since,
}

/// What a car waiting for its maps is, seen from the one driving meanwhile.
enum Since {
    /// The same car, worked on: the driving one's tree as it was then, with its wear. What
    /// that one has worn since is on the parts it still has.
    Worked(Item),
    /// Another car, in this condition: the one driving is no concern of it.
    Another(Condition),
}

impl Pending {
    /// The condition the car is to be in, with the one driving, built of `driven`, being in
    /// `now`.
    fn condition(&self, driven: &CarSpec, now: &Condition) -> Condition {
        let was = match &self.since {
            Since::Another(condition) => return condition.clone(),
            Since::Worked(was) => was,
        };
        let catalogue = &self.spec.build.catalogue;
        let (mut car, mut driven) = (self.spec.car.clone(), driven.car.clone());
        now.put_on(catalogue, &mut driven);
        saved::wear_on(catalogue, &mut car, was, &driven);
        Condition::of_parts(catalogue, &car, now.fuel, now.grade)
    }
}

/// A player's own car while they drive a lent one: what it's built of, the car, and a change
/// of it whose maps are still baking.
struct Own {
    spec: Option<CarSpec>,
    car: Car,
    pending: Option<Pending>,
    baking: Option<Ticket>,
}

/// Where the server puts a car: at rest at `at` (map x, z) facing `yaw`, with the
/// parking brake on if `parked` (else off: on a race's grid), held still for `hold` (s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: Vec2,
    pub yaw: f32,
    pub parked: bool,
    pub hold: f32,
    /// The engine started there if it can run (an event's round start; `Car::start_engine`);
    /// else it's as it was (running, stalled or switched off).
    pub start: bool,
}

impl Spot {
    /// Puts `car` there, as it was otherwise.
    fn put(&self, car: &mut Car, terrain: &Terrain) {
        car.place(terrain, self.at, self.yaw);
        car.parking_brake = self.parked;
        car.hold = self.hold;
        if self.start {
            car.start_engine();
        }
    }
}

/// How the copy followed the player's car lately.
#[derive(Default)]
struct Report {
    since: f64,
    /// Steps driven with a guess for an input that didn't come in time.
    guessed: usize,
    /// Times the offset was set afresh.
    anchored: usize,
    steps: usize,
    time: Duration,
}

impl Shadow {
    /// The car of an AI driver, which is given each step's input as it comes
    /// (`drive_now`): no network, so no offset, margin or guesses.
    pub fn direct() -> Self {
        Self {
            direct: true,
            offset: Some(0),
            ..default()
        }
    }

    /// Server step `tick`'s input for the car of an AI driver (`direct`).
    pub fn drive_now(&mut self, tick: u32, input: DriverInput) {
        let step = tick.wrapping_add(self.offset.unwrap_or(0));
        self.inputs.insert(step, input);
        self.latest = Some(step);
    }

    /// The car as the server has it, to change (an AI driver's, set up its way).
    pub fn latest_mut(&mut self) -> Option<&mut Car> {
        self.car.as_mut()
    }

    /// The player's car is built of `spec` from now on, as worn and as full as it is.
    pub fn set_spec(&mut self, spec: CarSpec, baked: &mut BakedMaps) {
        if self.spec() == Some(&spec) {
            return;
        }
        let condition = self.whole().map(|(_, now)| now);
        self.replace(spec, condition, false, baked);
    }

    /// The player's car, worked on: built of `spec` (its parts with their wear) from now on,
    /// in `condition`.
    pub fn worked(&mut self, spec: CarSpec, condition: Condition, baked: &mut BakedMaps) {
        self.replace(spec, Some(condition), false, baked);
    }

    /// Another car is the player's to drive from now on: built of `spec`, in `condition`.
    pub fn set_another(&mut self, spec: CarSpec, condition: Condition, baked: &mut BakedMaps) {
        self.replace(spec, Some(condition), true, baked);
    }

    /// The player's car is built of `spec` from now on, in `condition` (none: new, its tank
    /// full), or `another` car than the one driven till now: at once, or once its engine's
    /// maps are baked (`pending`).
    fn replace(
        &mut self,
        mut spec: CarSpec,
        condition: Option<Condition>,
        another: bool,
        baked: &mut BakedMaps,
    ) {
        if self.own.is_some() {
            return;
        }
        let hardware = spec.parts.hardware();
        let print = fingerprint(&hardware);
        // (Those of the car driving, if it's still that engine.)
        let driving = || {
            let engine = &self.car.as_ref()?.setup.engine;
            (engine.parts.runs() && fingerprint(&engine.build.hardware) == print)
                .then(|| engine.build.maps.clone())
        };
        let maps = (spec.stock_maps())
            .or_else(|| baked.maps(print))
            .or_else(driving);
        if maps.is_none()
            && let (Some(car), Some(driven)) = (&self.car, &self.spec)
        {
            // The car drives on as it is until the new engine's maps are baked.
            if self
                .baking
                .as_ref()
                .is_none_or(|baking| baking.print != print)
            {
                self.baking = Some(baked.want(&hardware, self.counted.as_deref()));
            }
            let waited_for = self.pending.as_ref().map(|pending| &pending.since);
            let another = another || matches!(waited_for, Some(Since::Another(_)));
            let catalogue = spec.build.catalogue.clone();
            let since = match condition {
                Some(condition) if another => Since::Another(condition),
                condition => {
                    if let Some(condition) = condition {
                        condition.put_on(&catalogue, &mut spec.car);
                    }
                    let mut was = driven.car.clone();
                    Condition::of(car).put_on(&catalogue, &mut was);
                    Since::Worked(was)
                }
            };
            self.pending = Some(Pending { spec, since });
            return;
        }
        self.pending = None;
        self.condition = condition;
        self.build(spec, maps, baked);
    }

    /// The car is built of `spec` from now on: with `maps`, or once they're baked.
    fn build(&mut self, spec: CarSpec, maps: Option<EngineMaps>, baked: &mut BakedMaps) {
        // The new car goes where the old one is.
        if let Some(car) = &self.car {
            self.anchor = Some(Spot {
                at: car.body.position.xz(),
                yaw: heading(car.body.rotation),
                parked: car.parking_brake,
                hold: car.hold,
                start: false,
            });
        }
        self.built = None;
        self.baking = None;
        self.car = None;
        self.run = None;
        match maps {
            Some(maps) => self.built = Some(spec_car(&spec, maps)),
            None => {
                self.baking = Some(baked.want(&spec.parts.hardware(), self.counted.as_deref()));
            }
        }
        self.spec = Some(spec);
    }

    /// A new tune on the car's ECU (from its laptop, see `stash::laptop_tune`): the spec's
    /// and the car's, built or driving, which drives on as it is with it.
    pub fn retune(&mut self, ecu: crate::physics::engine::ecu::Ecu) {
        for car in [&mut self.car, &mut self.built].into_iter().flatten() {
            car.setup.engine.build.ecu = ecu.clone();
        }
        if let Some(spec) = &mut self.spec {
            spec.ecu = ecu;
        }
    }

    /// The seat's or a mirror's knob set from the driver's seat (`stash::adjust`): the spec's and the
    /// car's, built or driving, which drives on as it is.
    pub fn adjust(&mut self, path: &[u8], knob: u8, value: f32) {
        for car in [&mut self.car, &mut self.built].into_iter().flatten() {
            car.setup.adjust(path, knob, value);
        }
        if let Some(spec) = &mut self.spec {
            crate::fitting::set_knob_at(&mut spec.car, path, knob, value);
        }
    }

    /// How many bakes come before the one its change waits for.
    pub fn bakes_before(&self, baked: &BakedMaps) -> usize {
        self.baking
            .as_ref()
            .map_or(0, |baking| baked.before(baking))
    }

    /// Whether a change waits for its engine's maps (the car driving on as it was).
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether the car was built anew from a change that waited for its maps since this
    /// was last asked: the player's to be told (`ToClient::YourCar`).
    pub fn take_switched(&mut self) -> bool {
        std::mem::take(&mut self.switched)
    }

    /// The player's own car (theirs while they drive a lent one) as it's to be saved,
    /// parked, traded in or worked on: what it's built of and its condition. With a change
    /// waiting for its maps, that's the car changed, as worn and as full as the one driving
    /// by now; one not started yet is as it's to start.
    pub fn whole(&self) -> Option<(CarSpec, Condition)> {
        let (spec, car, pending) = match &self.own {
            Some(own) => (own.spec.as_ref()?, Some(&own.car), own.pending.as_ref()),
            None => (
                self.spec.as_ref()?,
                self.car.as_ref(),
                self.pending.as_ref(),
            ),
        };
        let Some(car) = car else {
            let condition = self.condition.clone().unwrap_or_else(|| {
                let tank = spec.build.chassis().tank.litres;
                let grade = Grade::petrol(spec.parts.octane());
                Condition::of_parts(&spec.build.catalogue, &spec.car, tank, grade)
            });
            return Some((spec.clone(), condition));
        };
        let now = Condition::of(car);
        Some(match pending {
            Some(pending) => (pending.spec.clone(), pending.condition(spec, &now)),
            None => (spec.clone(), now),
        })
    }

    /// The driver's inputs in the steps up to `last`, the latest last, come by server
    /// step `tick`. After a stall of the server's own (`stalled`: they came meanwhile,
    /// when isn't known) they're only kept: the offset follows the way to the player,
    /// never the server's hiccups. (Not those `TOO_EARLY` even so: the offset would have to
    /// be set afresh for them, and none that come after would be new.)
    pub fn take_inputs(&mut self, last: u32, inputs: &[DriverInput], tick: u32, stalled: bool) {
        let due = |offset: u32| steps_after(last.wrapping_sub(offset), tick);
        if stalled && self.offset.map(due).is_some_and(|early| early > TOO_EARLY) {
            return;
        }
        let first = last.wrapping_sub(inputs.len() as u32 - 1);
        for (i, input) in inputs.iter().enumerate() {
            let step = first.wrapping_add(i as u32);
            self.inputs.insert(step, *input);
        }
        // The first step new in this message (none: nothing new).
        let new = match self.latest {
            Some(latest) if steps_after(last, latest) <= 0 => return,
            Some(latest) if steps_after(last, latest) <= inputs.len() as i32 => {
                latest.wrapping_add(1)
            }
            _ => last,
        };
        self.latest = Some(last);
        // How early the first new one came: the steps until it's driven (a game whose
        // frames are long sends many at once, and the server mustn't run out between).
        let early = self
            .offset
            .map(|offset| steps_after(new.wrapping_sub(offset), tick));
        match early {
            Some(_) if stalled => {}
            Some(early) if (-TOO_LATE..=TOO_EARLY).contains(&early) => {
                self.early = Some(self.early.map_or(early, |least| least.min(early)));
                // (The car takes up the server's new numbering of its steps.)
                let offset = self.offset.expect("an offset");
                let (start, least) = self.window.get_or_insert((tick, early));
                *least = (*least).min(early);
                if early < 0 {
                    self.offset = Some(offset.wrapping_add_signed(early - MARGIN));
                    self.report.anchored += 1;
                    self.window = None;
                } else if steps_after(tick, *start) >= WINDOW {
                    let spare = *least - MARGIN;
                    if spare > SLACK {
                        let shrink = (spare / SHRINK).max(1);
                        self.offset = Some(offset.wrapping_add_signed(shrink));
                        self.report.anchored += 1;
                    }
                    self.window = None;
                }
            }
            _ => {
                // First inputs, or a game far off: from now on they come just in time.
                if early.is_some() {
                    self.report.anchored += 1;
                    self.renumbered = true;
                }
                self.offset = Some(last.wrapping_sub(tick.wrapping_add(MARGIN as u32)));
                self.early = Some(MARGIN);
                self.window = None;
            }
        }
        // Without a copy to drive, only the latest are any use.
        while self.car.is_none() && self.inputs.len() > KEPT as usize {
            self.inputs.pop_first();
        }
    }

    /// How early the player's inputs came since this was last asked (steps), if any came.
    pub fn take_early(&mut self) -> Option<i32> {
        self.early.take()
    }

    /// The player's game put its car somewhere: its whole state (screenshots only, see
    /// `Server::trust_placements`), taken up as a move.
    pub fn put_state(&mut self, state: &[u8]) {
        let taken = self.taken();
        let Some(car) = self.car.as_mut() else {
            // It starts so.
            self.put = Some(state.to_vec());
            return;
        };
        if !taken && snapshot::load(car, state) {
            self.moved = self.moved.wrapping_add(1);
            self.tell(self.done);
        }
    }

    /// Fills the car up with `litres` of `grade` (as far as the tank takes them), if it may
    /// be refuelled (stopped at a gas station), as a move. How much went in.
    pub fn fill(&mut self, litres: f32, grade: Grade) -> f32 {
        let Some(car) = self.car.as_mut().filter(|_| self.refuel) else {
            return 0.0;
        };
        if !litres.is_finite() || !grade.is_finite() {
            return 0.0;
        }
        let before = car.fuel.litres();
        let tank = car.setup.tank;
        car.fuel.fill(&tank, litres, grade.held());
        let filled = car.fuel.litres() - before;
        car.load_fuel();
        self.moved = self.moved.wrapping_add(1);
        self.tell(self.done);
        filled
    }

    /// The car's latest state for the player, if there's a new one.
    pub fn take_yours(&mut self) -> Option<Yours> {
        self.yours.take()
    }

    /// What the player's game asks of the dyno: a run is taken only stopped at a dyno, of
    /// their own car, one at a time (refused otherwise), and starts with the car's next
    /// step (`roll`).
    pub fn dyno(&mut self, ask: DynoAsk) {
        match ask {
            DynoAsk::Run { hold } => {
                let why = if !self.at_dyno {
                    Some("Stop at a dyno for a run.")
                } else if self.own.is_some() {
                    Some("Not with a lent car.")
                } else if self.run.is_some() || self.wanted.is_some() {
                    Some("The dyno is running.")
                } else {
                    None
                };
                match why {
                    Some(why) => self.said.push(DynoSaid::Refused(why.to_string())),
                    None => self.wanted = Some(hold),
                }
            }
            DynoAsk::Hold(hold) => {
                if let (Some(car), Some((rollers, _))) = (&self.car, &mut self.run) {
                    rollers.hold_at(car, hold);
                }
            }
            DynoAsk::Stop => {
                if let (Some(car), Some((rollers, _))) = (&mut self.car, &mut self.run)
                    && rollers.hold.is_some()
                {
                    rollers.stop(car);
                }
            }
        }
    }

    /// What's to be said to the player about the dyno since this was last asked.
    pub fn take_said(&mut self) -> Vec<DynoSaid> {
        std::mem::take(&mut self.said)
    }

    /// Whether the car is on a dyno's rollers, and how fast they turn (m/s).
    pub fn on_rollers(&self) -> Option<f32> {
        self.run.as_ref().map(|(rollers, _)| rollers.speed())
    }

    /// The car's step on the dyno, with its driver away from the wheel or not: a run
    /// asked for starts once the car is there as it's to be (not away, without fuel or
    /// with a dead engine: refused), and the run under way goes a step on; whether it
    /// did (the car isn't stepped on the road then). The run over, or the driver back at
    /// the wheel, the car is off the rollers as the run left it, as a move.
    fn roll(&mut self, away: bool) -> bool {
        let built = self.pending.is_none() && self.baking.is_none() && self.built.is_none();
        if let (Some(car), true, Some(hold)) = (&mut self.car, built, self.wanted) {
            self.wanted = None;
            let why = if !away || self.rescue.busy() || self.trip.is_some() {
                Some("Nobody may sit in the car on the rollers.")
            } else {
                rollers::cannot_run(car)
            };
            self.said.push(match why {
                Some(why) => DynoSaid::Refused(why.to_string()),
                None => {
                    let state = snapshot::save(car);
                    self.run = Some(Rollers::start(car, hold));
                    DynoSaid::Started { state }
                }
            });
        }
        let (Some(car), Some((rollers, _))) = (&mut self.car, &mut self.run) else {
            return false;
        };
        if away {
            rollers.step(car, STEP);
        }
        if !away || rollers.stage == Stage::Done {
            self.unstrap();
            self.moved = self.moved.wrapping_add(1);
            self.tell(self.done);
        }
        away
    }

    /// Off the rollers, if the car is on them: as it is, but for what strapping it down
    /// changed.
    fn unstrap(&mut self) {
        if let (Some(car), Some((_, strapped))) = (&mut self.car, self.run.take()) {
            strapped.undo(car);
        }
    }

    /// What the car is built of, as the server has it: as it's to be, if a change waits
    /// for its engine's maps (what's changed further builds on).
    pub fn spec(&self) -> Option<&CarSpec> {
        (self.pending.as_ref().map(|pending| &pending.spec)).or(self.spec.as_ref())
    }

    /// What the car driving is built of (what the player's game is to build).
    pub fn driven(&self) -> Option<&CarSpec> {
        self.spec.as_ref()
    }

    /// Moves the car to `spot`, as it was otherwise (a rescue under way lets go). A car not
    /// started yet starts there.
    pub fn put(&mut self, terrain: &Terrain, spot: Spot) {
        if self.car.is_some() {
            self.change(|car| spot.put(car, terrain));
        } else {
            self.anchor = Some(spot);
        }
    }

    /// Changes the car by `change` (off a dyno's rollers), as a move: a rescue under way
    /// lets go, and the player's game takes up the car as it is now. Nothing without a car.
    pub fn change(&mut self, change: impl FnOnce(&mut Car)) {
        let Some(car) = &mut self.car else {
            return;
        };
        if let Some((_, strapped)) = self.run.take() {
            strapped.undo(car);
        }
        change(car);
        // (Maybe another car, lent or given back: the state checked was the old one's.)
        self.sound.clear();
        self.rescue.let_go();
        self.trip = None;
        self.moved = self.moved.wrapping_add(1);
        self.tell(self.done);
    }

    /// Where a car built while there's none (`take_car`) starts.
    pub fn anchor(&mut self, spot: Spot) {
        self.anchor = Some(spot);
    }

    /// The car's state after `step` for the player, now (an AI driver's: nobody).
    fn tell(&mut self, step: u32) {
        let Some(car) = self.car.as_ref().filter(|_| !self.direct) else {
            return;
        };
        self.taken = self.has_car();
        self.yours = Some(Yours {
            step,
            time: self.time,
            moved: self.moved,
            taken: (self.taken).then(|| match &self.trip {
                Some((trip, name, _)) if trip.holding() => {
                    Taken::Rescued(format!("Flying to {name}\n{WAITING}"))
                }
                Some((trip, name, pace)) => {
                    let left = trip.time_left().max(0.0) / pace.max(1e-3);
                    Taken::Rescued(format!("Flying to {name}\nLanding in {:.0} s", left.ceil()))
                }
                None if self.rescue.has_car() => Taken::Rescued(RESCUED.to_string()),
                None => Taken::Held,
            }),
            state: snapshot::save(car),
        });
    }

    /// Takes the player's car away (their own, if they drive a lent one): what it's built
    /// of and its condition (`whole`). Afterwards there's no car, as before the first; a car
    /// built anew later goes where `put` says.
    pub fn take_car(&mut self) -> Option<(CarSpec, Condition)> {
        self.unstrap();
        let kept = self.whole();
        // (Moved: the player's game takes up whatever state comes next.)
        *self = Self {
            moved: self.moved.wrapping_add(1),
            ..default()
        };
        kept
    }

    /// Whether the player drives a car lent for an event's round (theirs is kept).
    pub fn lent(&self) -> bool {
        self.own.is_some()
    }

    /// The special rescue: a car that can't drive (`Car::stranded`) carried by the rescue
    /// helicopter to `at` (map x, z), facing `yaw` (a shop's marker). Nothing for a car that
    /// can drive, or while a rescue is under way.
    pub fn special_rescue(&mut self, terrain: &Terrain, at: Vec2, yaw: f32) {
        if let Some(car) = &self.car
            && car.stranded()
            && !self.rescue.busy()
            && self.trip.is_none()
            && self.own.is_none()
        {
            self.rescue.call(car, terrain, at, yaw);
        }
    }

    /// Quick travel: the rocket flies the car to `at` (map x, z), facing `yaw`, the place
    /// called `name` (told the player while it flies), its clock running at `pace` (1 but
    /// in shots). Refused (why) without a car, for one moving (faster than
    /// `TRAVEL_STOPPED`), one the server has already (rescued, travelling, held while its
    /// player watches another), in a shop's scene or on a dyno's rollers. Whether the
    /// player is in an event is `net::travel`'s to check.
    pub fn travel(
        &mut self,
        terrain: &Terrain,
        (at, yaw): (Vec2, f32),
        (name, pace): (&str, f32),
    ) -> Result<(), &'static str> {
        let Some(car) = &self.car else {
            return Err(TRAVEL_NO_CAR);
        };
        if self.rescue.busy() || self.held || self.trip.is_some() {
            return Err(TRAVEL_BUSY);
        }
        if self.scene || self.run.is_some() || self.wanted.is_some() {
            return Err(TRAVEL_SHOP);
        }
        if car.body.velocity.length() > TRAVEL_STOPPED {
            return Err(TRAVEL_MOVING);
        }
        let trip = Trip::new(car, terrain, at, yaw);
        self.trip = Some((trip, name.to_string(), pace));
        Ok(())
    }

    /// The player's game has the map round where the rocket flies the car: it may land.
    pub fn trip_ready(&mut self) {
        if let Some((trip, ..)) = &mut self.trip {
            trip.ready();
        }
    }

    /// The rocket's flight, while it flies the car on a quick travel.
    pub fn trip(&self) -> Option<&Trip> {
        self.trip.as_ref().map(|(trip, ..)| trip)
    }

    /// Whether the rocket flies the car on a quick travel.
    pub fn travelling(&self) -> bool {
        self.trip.is_some()
    }

    /// Whether the server has the car (the rescue helicopter is coming for it or carrying
    /// it, or the rocket flies it): the player's input does nothing.
    pub fn taken(&self) -> bool {
        self.rescue.has_car() || self.trip.is_some()
    }

    /// Where what's sent to the player and what traffic drives round centre: their car,
    /// but on a quick travel the nearer end of the trip (not the sky in between).
    pub fn interest(&self) -> Option<Vec3> {
        let at = self.position()?;
        let Some(trip) = self.trip() else {
            return Some(at);
        };
        let (from, (to, _)) = (trip.from(), trip.to());
        let end = if at.xz().distance(from) <= at.xz().distance(to) {
            from
        } else {
            to
        };
        Some(Vec3::new(end.x, at.y.min(trip.clouds_now()), end.y))
    }

    /// Holds the car (or lets it go) while its player watches another: nobody at the wheel,
    /// but it brakes to a stop and parks, as a car seen and run into like any other (no
    /// ghost, unlike a rescue's). The player's game is told the server has it, and given it
    /// back as a move.
    pub fn hold(&mut self, on: bool) {
        self.held = on;
    }

    /// Whether the car is held while its player watches another (`hold`).
    pub fn held(&self) -> bool {
        self.held
    }

    /// Whether the server has the car, either way (`taken`, `held`): the player's input
    /// does nothing, and their game only shows the car as the server sends it.
    pub fn has_car(&self) -> bool {
        self.taken() || self.held
    }

    /// The rescue helicopter's pose, while there is one, as of `time`.
    pub fn heli(&self, time: f64) -> Option<HeliPose> {
        self.rescue.pose(time)
    }

    /// The rocket's state for the games, while it flies the car.
    pub fn rocket(&self) -> Option<RocketState> {
        let trip = self.trip()?;
        Some(RocketState {
            clock: trip.clock(),
            clouds: trip.clouds_now(),
            held: trip.holding(),
        })
    }

    /// Lends the player a car of `spec` (a factory build) at `spot`, keeping theirs until
    /// `give_back`. Without a car of theirs yet, or maps for it (stock, or baked here), or
    /// with one lent already (a time trial started again), the car is only put there, as
    /// it is.
    pub fn lend(
        &mut self,
        spec: CarSpec,
        baked: &mut BakedMaps,
        terrain: &Terrain,
        spot: Spot,
    ) -> Option<CarSpec> {
        let maps = (spec.stock_maps()).or_else(|| baked.maps(fingerprint(&spec.parts.hardware())));
        self.unstrap();
        self.wanted = None;
        // (Their car is taken only once the lent one surely comes, or it'd be lost.)
        let (Some(maps), None, true) = (maps, &self.own, self.car.is_some()) else {
            self.put(terrain, spot);
            return None;
        };
        let own = self.car.take()?;
        let mut lent = spec_car(&spec, maps);
        // (Counting the player's presses on from where theirs is, too.)
        lent.keep_settings(&own);
        // (A change of theirs waiting for its maps goes on waiting.)
        self.own = Some(Own {
            spec: self.spec.replace(spec.clone()),
            car: own,
            pending: self.pending.take(),
            baking: self.baking.take(),
        });
        self.built = None;
        self.car = Some(lent);
        self.put(terrain, spot);
        Some(spec)
    }

    /// Gives the player their own car back at `spot`, as it was when the lent one came (a
    /// change of it waiting for its maps is made once they're there); without one lent, only
    /// puts theirs there.
    pub fn give_back(&mut self, terrain: &Terrain, spot: Spot) -> Option<CarSpec> {
        let given = self.own.take().map(|own| {
            self.spec = own.spec;
            self.pending = own.pending;
            self.baking = own.baking;
            let mut own = own.car;
            self.built = None;
            // (It goes on counting presses where the lent car left off: those meanwhile
            // were the lent car's, and far ahead they'd look behind and count nothing.)
            if let Some(lent) = &self.car {
                own.controls.counted = lent.controls.counted;
            }
            self.car = Some(own);
            self.spec.clone()
        });
        self.put(terrain, spot);
        given.flatten()
    }

    /// How far before its middle the car's front axle is (a `CarSetup`'s `front_z`): the
    /// car driving, or the one built and about to start.
    pub fn front_z(&self) -> Option<f32> {
        let car = self.car.as_ref().or(self.built.as_ref())?;
        Some(car.setup.front_z)
    }

    /// The player's step the car was last driven through (0 before it's started).
    pub fn done(&self) -> u32 {
        self.done
    }

    /// Where the car is, as the server has it (none before it's started).
    pub fn position(&self) -> Option<Vec3> {
        self.car.as_ref().map(|car| car.body.position)
    }

    /// The car as the server has it, whether the player's inputs come or not (none before
    /// it's started).
    pub fn latest(&self) -> Option<&Car> {
        self.car.as_ref()
    }

    /// The car as the server drives it, while the player's inputs come (a game that
    /// stopped sending them, a browser tab hidden, isn't driving it).
    pub fn car(&self) -> Option<&Car> {
        let latest = self.latest?;
        self.car
            .as_ref()
            .filter(|_| steps_after(self.done, latest) <= SILENT as i32)
    }

    /// Server step `tick`, ending at `time` (the server's clock): drives the copy through
    /// the player's step for it, each step `step` in the wakes of `wakes(step)` (the other
    /// cars' bodies and boxes, see `slipstream`; none met in a shop's scene or on a dyno).
    /// Steps the offset moved on past (`SHRINK`) are driven too, `CATCH_UP` more a
    /// server step until it's there, never skipped; moved back (inputs late), the step is
    /// driven again. The rest of the step, after the cars met, is `finish_step`.
    pub fn step(
        &mut self,
        tick: u32,
        time: f64,
        terrain: &Terrain,
        wakes: impl Fn(u32) -> Vec<(RigidBody, Obb)>,
    ) -> bool {
        let (Some(_), Some(offset)) = (&self.car, self.offset) else {
            return false;
        };
        let target = tick.wrapping_add(offset);
        // (Not from the step after the last when the offset was set afresh: the car goes
        // on, and the player's game takes up the server's numbering of its state.)
        let behind = steps_after(target, self.done);
        let (first, count) = if self.renumbered || behind <= 1 {
            (target, 1)
        } else {
            let count = behind.min(1 + CATCH_UP);
            (self.done.wrapping_add(1), count as u32)
        };
        self.renumbered = false;
        self.keep_weather();
        let started = Instant::now();
        self.time = time;
        self.started = Some(started);
        let mut stepped = false;
        for k in 0..count {
            let step = first.wrapping_add(k);
            stepped |= self.drive_step(step, terrain, &wakes);
        }
        stepped
    }

    /// Keeps the car in its world's weather (`climate`) before its steps: a car new to
    /// it afresh, one whose world's weather changed (into or out of an event's round with
    /// its own) or whose clock strayed set again. Either as a move: the player's game takes
    /// it up from the step it's at, never a correction.
    fn keep_weather(&mut self) {
        let (Some(car), Some(wanted)) = (&mut self.car, self.climate) else {
            return;
        };
        match &car.climate {
            None => car.into_climate(wanted, true),
            Some(climate) if climate.strays(&wanted) => car.into_climate(wanted, false),
            Some(_) => return,
        }
        self.moved = self.moved.wrapping_add(1);
        self.tell(self.done);
    }

    /// Drives the copy through the player's step `step` (see `step`).
    fn drive_step(
        &mut self,
        step: u32,
        terrain: &Terrain,
        wakes: impl Fn(u32) -> Vec<(RigidBody, Obb)>,
    ) -> bool {
        let input = match self.inputs.get(&step) {
            Some(&input) => {
                self.scene = input.away;
                input
            }
            None => {
                self.report.guessed += 1;
                let input = guess(&self.inputs, self.latest, step);
                self.inputs.insert(step, input);
                input
            }
        };
        self.done = step;
        // On a dyno's rollers, the car isn't driven on the road.
        if self.roll(input.away) {
            // (Presses meanwhile count for nothing, as away from the wheel.)
            if let Some(car) = &mut self.car {
                input.presses.count(&mut car.controls.counted);
            }
            self.rescue.let_go();
            self.recover(terrain);
            return true;
        }
        let has_car = self.has_car();
        let Some(car) = &mut self.car else {
            return false;
        };
        // R calls the rescue (as the rules say), and so does a car past the rescue line
        // near the map's edge (where the rules have none, to the road; not on a map
        // without roads, with nowhere to take it); nobody at the wheel lets it go.
        let pressed = car.pressed(&input).any(Button::Reset);
        let position = car.body.position;
        if input.away {
            self.rescue.let_go();
        } else if !self.rescue.busy() && !self.held && self.trip.is_none() {
            if pressed {
                self.rescue.press(self.rule, car, terrain, step as u64);
            } else if !terrain.inside(position.x, position.z) && !terrain.roads.is_empty() {
                let rule = match self.rule {
                    ResetRule::Never => ResetRule::Road,
                    rule => rule,
                };
                self.rescue.press(rule, car, terrain, step as u64);
            }
        }
        // While the server has the car, the player's input does nothing (held, it parks
        // once it's slow).
        let input = DriverInput {
            away: input.away || has_car,
            ..input
        };
        car.in_scene(self.scene);
        car.drive(&input, STEP);
        if self.held {
            car.park();
        }
        let air = if input.away {
            Air::CLEAR
        } else {
            let others = wakes(step);
            let others = others.iter().map(|(body, hull)| (body, hull));
            slipstream::air((&car.body, &car.setup.hull), others)
        };
        step_car_in(car, terrain, self.barriers.as_deref(), air, STEP);
        self.recover(terrain);
        true
    }

    /// The guard against a simulation that blew up (a number in the car's state no longer
    /// finite; such a state can't be sent, and never comes right by itself): the car is as
    /// it was when last checked, but at rest on the nearest road from there, as a move.
    /// Checked after the car's step and again once the cars have met.
    fn recover(&mut self, terrain: &Terrain) {
        let Some(car) = self.car.as_mut() else {
            return;
        };
        if snapshot::sound(car, &mut self.checked) {
            std::mem::swap(&mut self.sound, &mut self.checked);
            return;
        }
        if !snapshot::load(car, &self.sound) {
            // (Never checked: poisoned as it started. A new car of its build, there.)
            let setup = car.setup.clone();
            *car = Car::spawn_at(setup, terrain, 0.0, 0.0, 0.0);
            car.controls.counted = None;
        }
        if let Some((_, strapped)) = self.run.take() {
            strapped.undo(car);
        }
        let (was, yaw) = (car.body.position.xz(), heading(car.body.rotation));
        warn!("A car's simulation blew up at {was}: put back on the road");
        let facing = Vec2::new(-maths::sin(yaw), -maths::cos(yaw));
        // (On a quick travel, on the point it was flying to.)
        let (at, yaw) = match self.trip.take() {
            Some((trip, ..)) => trip.to(),
            None => terrain.drive_spot(was, facing).unwrap_or((was, yaw)),
        };
        car.place(terrain, at, yaw);
        car.hold = 0.0;
        self.rescue.let_go();
        self.moved = self.moved.wrapping_add(1);
        self.tell(self.done);
    }

    /// The end of the step `step` began, once the cars have met: the rescue flies on, and
    /// the car's state is sent now and then.
    pub fn finish_step(&mut self, terrain: &Terrain) {
        let (Some(car), Some(started)) = (&mut self.car, self.started.take()) else {
            return;
        };
        let step = self.done;
        fly(&mut self.rescue, car, terrain, STEP);
        if let Some((trip, _, pace)) = &mut self.trip
            && trip.fly(car, terrain, STEP, *pace)
        {
            self.trip = None;
        }
        self.recover(terrain);
        // The server takes the car, or gives it back (set down: a move), and says so at
        // once.
        let taken = self.has_car();
        if taken != self.taken {
            if !taken {
                self.moved = self.moved.wrapping_add(1);
            }
            self.tell(step);
        } else if step.is_multiple_of(YOURS_STEPS) {
            self.tell(step);
        }
        let report = &mut self.report;
        report.steps += 1;
        report.time += started.elapsed();
        self.inputs
            .retain(|&kept, _| steps_after(step, kept) < KEPT as i32);
    }

    /// Between server frames, `tick` the last server step (ending at `time`): finishes
    /// baking, starts a car built, and logs how it went now and then (as `who`'s car).
    pub fn update(
        &mut self,
        terrain: &Terrain,
        baked: &mut BakedMaps,
        (tick, time): (u32, f64),
        now: f64,
        who: &str,
    ) {
        self.finish_baking(baked);
        self.start(tick, time, terrain);
        self.log(now, who);
    }

    /// Starts a car built, once its player's inputs come and it has somewhere to go: there
    /// at rest, in the condition it's to be in, driven from the step due now on.
    fn start(&mut self, tick: u32, time: f64, terrain: &Terrain) {
        let (None, Some(offset), Some(_)) = (&self.car, self.offset, &self.built) else {
            return;
        };
        // (Not before the player's inputs reach that far: driven from a step before their
        // first, it would go on guesses.)
        let done = tick.wrapping_add(offset);
        if (self.anchor.is_none() && self.put.is_none())
            || (!self.direct && !self.inputs.contains_key(&done.wrapping_add(1)))
        {
            return;
        }
        let mut car = self.built.take().expect("a car built");
        if !self.direct {
            // (The player's presses so far aren't this car's: taken up as they come.)
            car.controls.counted = None;
        }
        if let Some(spot) = self.anchor.take() {
            spot.put(&mut car, terrain);
        }
        if let Some(condition) = self.condition.take() {
            condition.apply(&mut car);
        }
        // Put into the world afresh, the engine runs (user's decision), unless it can't:
        // dead or a dry tank, it's switched off.
        car.drivetrain.stop();
        car.start_engine();
        // Into the weather afresh: its tires and brakes at the air's temperature.
        if let Some(climate) = self.climate {
            car.into_climate(climate, true);
        }
        if let Some(state) = self.put.take() {
            snapshot::load(&mut car, &state);
        }
        self.car = Some(car);
        self.sound.clear();
        self.done = done;
        self.time = time;
        self.moved = self.moved.wrapping_add(1);
        self.tell(self.done);
    }

    fn finish_baking(&mut self, baked: &mut BakedMaps) {
        let Some(print) = self.baking.as_ref().map(|baking| baking.print) else {
            return;
        };
        let Some(maps) = baked.maps(print) else {
            // (Baked while a lent car was driven, and dropped for others' since.)
            if !baked.coming(print)
                && let Some(spec) = self.spec()
            {
                self.baking = Some(baked.want(&spec.parts.hardware(), self.counted.as_deref()));
            }
            return;
        };
        self.baking = None;
        if self.pending.is_some() {
            if let Some((spec, condition)) = self.whole() {
                self.pending = None;
                self.condition = Some(condition);
                self.build(spec, Some(maps), baked);
                self.switched = true;
            }
        } else if let Some(spec) = &self.spec {
            self.built = Some(spec_car(spec, maps));
        }
    }

    fn log(&mut self, now: f64, who: &str) {
        let report = &mut self.report;
        if now - report.since < REPORT {
            return;
        }
        if report.steps > 0 {
            let cost = report.time.as_secs_f64() * 1e6 / report.steps.max(1) as f64;
            info!(
                "{who}'s car on the server: {} steps ({cost:.0} µs each), {} without their \
                 input in time, the offset moved {} times",
                report.steps, report.guessed, report.anchored,
            );
        }
        *report = Report {
            since: now,
            ..Report::default()
        };
    }

    /// Whether nobody's at the wheel, by the latest input (away in a shop's room).
    pub fn away(&self) -> bool {
        (self.latest.and_then(|latest| self.inputs.get(&latest))).is_some_and(|input| input.away)
    }

    /// The car as the server drives it, while the player's inputs come, to push about.
    pub fn car_mut(&mut self) -> Option<&mut Car> {
        let latest = self.latest?;
        let done = self.done;
        self.car
            .as_mut()
            .filter(|_| steps_after(done, latest) <= SILENT as i32)
    }

    /// The steps driven since the last log, how many with a guessed input, and how often
    /// the offset moved (for tests).
    #[cfg(test)]
    pub fn timing(&self) -> (usize, usize, usize) {
        let report = &self.report;
        (report.steps, report.guessed, report.anchored)
    }

    /// The player's step driven at server step 0 (for tests).
    #[cfg(test)]
    pub fn offset(&self) -> Option<u32> {
        self.offset
    }
}

/// A stand-in for the input of `step`, which didn't come in time: the one before (its
/// press counters too, so nothing's pressed anew); nobody at the wheel if the player's
/// been silent.
fn guess(inputs: &BTreeMap<u32, DriverInput>, latest: Option<u32>, step: u32) -> DriverInput {
    let silent = latest.is_none_or(|latest| steps_after(step, latest) > HOLD as i32);
    let before = inputs.range(..step).next_back().map(|(_, &input)| input);
    match before {
        Some(input) if !silent => input,
        Some(input) => DriverInput {
            away: true,
            traction_control: input.traction_control,
            abs: input.abs,
            presses: input.presses,
            ..default()
        },
        None => DriverInput {
            away: true,
            ..default()
        },
    }
}

/// A car of `spec` with `maps`, anywhere (`start` puts it somewhere).
fn spec_car(spec: &CarSpec, maps: EngineMaps) -> Car {
    Car::new(spec.setup_with(maps), Vec3::ZERO, Quat::IDENTITY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;

    #[test]
    fn a_press_in_an_input_that_came_late_is_pressed_in_the_next_step() {
        let terrain = Terrain::flat();
        let setup = CarSetup::default();
        let spec = CarSpec::of(&setup);
        let mut shadow = Shadow {
            car: Some(spec_car(&spec, spec.stock_maps().unwrap())),
            offset: Some(0),
            ..default()
        };
        shadow.take_inputs(1, &[DriverInput::default()], 0, false);
        // Step 2's input isn't there in time: guessed, without R (the counters of step
        // 1's).
        for tick in 1..=2 {
            shadow.step(tick, 0.0, &terrain, |_| Vec::new());
            shadow.finish_step(&terrain);
        }
        assert!(!shadow.taken());
        // It comes after all, R pressed (counted on in step 3's): pressed in step 3.
        let pressed = DriverInput::default().pressing(Button::Reset, 1);
        shadow.take_inputs(3, &[pressed, pressed], 2, false);
        shadow.step(3, 0.0, &terrain, |_| Vec::new());
        shadow.finish_step(&terrain);
        assert!(shadow.taken(), "R was lost");
    }

    /// Inputs numbered far ahead that come after a stall of the server's (when nothing says how
    /// early they are) don't have it keep all that follow for good.
    #[test]
    fn inputs_far_in_the_future_arent_kept() {
        let terrain = Terrain::flat();
        let spec = CarSpec::of(&CarSetup::default());
        let mut shadow = Shadow {
            car: Some(spec_car(&spec, spec.stock_maps().unwrap())),
            offset: Some(0),
            ..default()
        };
        shadow.take_inputs(4, &[DriverInput::default(); 4], 0, false);
        shadow.take_inputs(1 << 30, &[DriverInput::default()], 0, true);
        for tick in 1..=300 {
            // (All before the last one that came, and all long after the step driven.)
            let last = 10_000 + tick * 100;
            shadow.take_inputs(last, &[DriverInput::default(); 100], tick, false);
            shadow.step(tick, 0.0, &terrain, |_| Vec::new());
            shadow.finish_step(&terrain);
        }
        let kept = shadow.inputs.len();
        assert!(kept < 1_000, "{kept} inputs kept");
    }

    /// When an input comes late the offset moves back and steps already driven are driven
    /// again with their inputs: a press in them mustn't count again.
    #[test]
    fn a_press_in_a_step_driven_again_counts_once() {
        let terrain = Terrain::flat();
        let setup = CarSetup::default();
        let spec = CarSpec::of(&setup);
        let mut shadow = Shadow {
            car: Some(spec_car(&spec, spec.stock_maps().unwrap())),
            offset: Some(0),
            ..default()
        };
        // Steps 1 to 10 come in time, a shift up pressed in step 8.
        let inputs: Vec<DriverInput> = (1..=10)
            .map(|step| DriverInput::default().shifting(i8::from(step >= 8)))
            .collect();
        shadow.take_inputs(10, &inputs, 0, false);
        let gear = |shadow: &Shadow| shadow.latest().unwrap().drivetrain.selected_gear();
        let first = gear(&shadow);
        for tick in 1..=10 {
            shadow.step(tick, 0.0, &terrain, |_| Vec::new());
            shadow.finish_step(&terrain);
        }
        assert_eq!(gear(&shadow), first + 1);
        // Step 11's comes late: the offset moves back, steps 7 on are driven again.
        shadow.take_inputs(11, &[inputs[9]], 12, false);
        let done = shadow.done();
        for tick in 12..=20 {
            shadow.step(tick, 0.0, &terrain, |_| Vec::new());
            shadow.finish_step(&terrain);
        }
        assert!(
            done == 10 && shadow.done() < 20,
            "driven again from step {done}"
        );
        assert_eq!(gear(&shadow), first + 1, "the shift counted twice");
    }

    /// A car started in `condition` (joining, a new car, one built anew by a shop), its
    /// engine as it starts.
    fn started_in(condition: Option<Condition>) -> Shadow {
        let terrain = Terrain::flat();
        let mut baked = BakedMaps::default();
        let mut shadow = Shadow::default();
        let spec = CarSpec::of(&CarSetup::default());
        match condition {
            Some(condition) => shadow.set_another(spec, condition, &mut baked),
            None => shadow.set_spec(spec, &mut baked),
        }
        shadow.anchor(SPOT);
        shadow.take_inputs(8, &[DriverInput::default(); 8], 0, false);
        shadow.update(&terrain, &mut baked, (0, 0.0), 0.0, "Anna");
        shadow
    }

    const SPOT: Spot = Spot {
        at: Vec2::ZERO,
        yaw: 0.0,
        parked: true,
        hold: 0.0,
        start: false,
    };

    /// A car started (joining, a new car, one built anew by a shop) has its engine
    /// running, in neutral with the parking brake on; an event's round start (a spot that
    /// starts it) runs it unless it's dead; other moves leave it as it was.
    #[test]
    fn a_car_starts_running_and_a_round_start_runs_it() {
        let terrain = Terrain::flat();
        let mut shadow = started_in(None);
        let drivetrain = |shadow: &Shadow| shadow.latest().expect("started").drivetrain.clone();
        let started = drivetrain(&shadow);
        let idle = CarSetup::default().engine.idle_rpm();
        assert!(started.running && !started.switched_off() && started.rpm >= idle);
        assert_eq!(started.selected_gear(), 0);
        assert!(shadow.latest().unwrap().parking_brake);
        // Switched off and moved elsewhere: still off.
        shadow.car.as_mut().unwrap().drivetrain.switch_off();
        shadow.put(
            &terrain,
            Spot {
                at: Vec2::X,
                ..SPOT
            },
        );
        assert!(!drivetrain(&shadow).running);
        // A round's start: running.
        let round = Spot {
            start: true,
            ..SPOT
        };
        shadow.put(&terrain, round);
        let running = drivetrain(&shadow);
        assert!(running.running && !running.switched_off());
        // Stalled, put back after the round: stalled.
        shadow.car.as_mut().unwrap().drivetrain.running = false;
        shadow.put(&terrain, SPOT);
        assert!(!drivetrain(&shadow).running);
        // A blown engine stays dead at a round's start.
        shadow
            .car
            .as_mut()
            .unwrap()
            .drivetrain
            .engine
            .damage
            .bearings = 1.0;
        shadow.put(&terrain, round);
        assert!(!drivetrain(&shadow).running);
    }

    /// A car that can't run is started switched off, standing: a blown engine, a dry
    /// tank. The last drops in the tank still start it.
    #[test]
    fn a_dead_engine_or_a_dry_tank_starts_off() {
        let car = Car::new(CarSetup::default(), Vec3::ZERO, Quat::IDENTITY);
        let mut blown = Condition::of(&car);
        blown.damage.bearings = 1.0;
        let dry = Condition {
            fuel: 0.0,
            ..Condition::of(&car)
        };
        for (what, condition) in [("blown", blown), ("dry", dry)] {
            let shadow = started_in(Some(condition));
            let drivetrain = &shadow.latest().expect("started").drivetrain;
            assert!(
                !drivetrain.running && drivetrain.switched_off() && drivetrain.rpm == 0.0,
                "{what}"
            );
        }
        let low = Condition {
            fuel: 0.03 * car.setup.tank.litres,
            ..Condition::of(&car)
        };
        assert!(started_in(Some(low)).latest().unwrap().drivetrain.running);
    }

    /// A worn part swapped for a new one just like it (the old one kept by the shop): what the
    /// car is built of is the same, how worn it is isn't.
    #[test]
    fn a_part_swapped_for_the_same_one_new_is_new() {
        let spec = CarSpec::of(&CarSetup::default());
        let new = Condition::of(&Car::new(CarSetup::default(), Vec3::ZERO, Quat::IDENTITY));
        let mut worn = new.clone();
        worn.damage.turbo = 0.5;
        let mut shadow = started_in(Some(worn));
        let mut baked = BakedMaps::default();
        shadow.worked(spec, new, &mut baked);
        shadow.update(&Terrain::flat(), &mut baked, (0, 0.0), 0.0, "Anna");
        let car = shadow.latest().expect("started");
        assert_eq!(car.drivetrain.engine.damage.turbo, 0.0);
    }

    #[test]
    fn a_car_whose_simulation_blew_up_is_put_back_on_the_road() {
        let terrain = Terrain::baked();
        let (spawn, yaw) = terrain.road_spawns(&crate::terrain::Spawn::DEFAULT, 1, 0.0)[0];
        // 40 m off the road to the side.
        let off = spawn + 40.0 * Vec2::new(maths::cos(yaw), -maths::sin(yaw));
        let spec = CarSpec::of(&CarSetup::default());
        let mut car = spec_car(&spec, spec.stock_maps().unwrap());
        car.place(&terrain, off, yaw);
        car.fuel = crate::physics::fuel::Fuel::new(7.0);
        car.load_fuel();
        // An AI driver's car is guarded like a player's.
        for direct in [false, true] {
            let mut shadow = Shadow {
                car: Some(car.clone()),
                offset: Some(0),
                direct,
                ..default()
            };
            shadow.take_inputs(1, &[DriverInput::default()], 0, false);
            shadow.step(1, 0.0, &terrain, |_| Vec::new());
            shadow.finish_step(&terrain);
            assert_eq!(shadow.moved, 0);
            shadow.car.as_mut().unwrap().body.velocity.x = f32::NAN;
            shadow.car.as_mut().unwrap().drivetrain.rpm = f32::INFINITY;
            shadow.step(2, 0.0, &terrain, |_| Vec::new());
            shadow.finish_step(&terrain);
            let car = shadow.car.as_mut().unwrap();
            assert!(snapshot::sound(car, &mut Vec::new()), "still blown up");
            assert_eq!(shadow.moved, 1, "a move");
            // In the lane for the way it faces, at rest, as it was otherwise.
            let p = car.body.position.xz();
            let facing = (car.body.rotation * Vec3::NEG_Z).xz();
            let (lane, _) = terrain.drive_spot(p, facing).unwrap();
            assert!(p.distance(lane) < 0.1, "{p} isn't in the lane");
            assert!(p.distance(off) < 40.0, "{p} isn't the nearest road");
            assert!(car.body.velocity.length() < 0.5 && car.parking_brake);
            assert!((car.fuel.litres() - 7.0).abs() < 0.1);
            assert_eq!(shadow.yours.is_some(), !direct, "the player told at once");
        }
    }

    /// A car driven past the rescue line near the map's edge is rescued without R, by
    /// the rules where they have a rescue, else to the road (inside the barricades).
    #[test]
    fn a_car_past_the_rescue_line_is_rescued() {
        let terrain = Terrain::baked();
        let top = terrain.bounds().1.y;
        let spec = CarSpec::of(&CarSetup::default());
        let mut car = spec_car(&spec, spec.stock_maps().unwrap());
        // On the north edge's land, 15 m in: past the line, by the motorway leaving.
        let past = Vec2::new(2300.0, top - 15.0);
        car.place(&terrain, past, 0.0);
        let spot = Vec2::new(-87.0, 2286.0);
        for (rule, inside) in [
            (ResetRule::Never, true),
            (ResetRule::Spot(spot, 0.0), false),
        ] {
            let mut shadow = Shadow {
                car: Some(car.clone()),
                offset: Some(0),
                rule,
                ..default()
            };
            shadow.take_inputs(1, &[DriverInput::default()], 0, false);
            shadow.step(1, 0.0, &terrain, |_| Vec::new());
            shadow.finish_step(&terrain);
            assert!(shadow.taken(), "not rescued with {rule:?}");
            let to = shadow.rescue.set_down_at().unwrap();
            if inside {
                assert!(
                    terrain.set_down_inside(to),
                    "set down at {to}, outside the barricades"
                );
                assert!(to.distance(past) < 300.0, "set down far away at {to}");
            } else {
                assert_eq!(to, spot);
            }
        }
        // Inside the line, nothing.
        car.place(&terrain, Vec2::new(2300.0, top - 30.0), 0.0);
        let mut shadow = Shadow {
            car: Some(car),
            offset: Some(0),
            ..default()
        };
        shadow.take_inputs(1, &[DriverInput::default()], 0, false);
        shadow.step(1, 0.0, &terrain, |_| Vec::new());
        shadow.finish_step(&terrain);
        assert!(!shadow.taken());
    }
}
