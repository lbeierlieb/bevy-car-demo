//! Our car against the server's word. The server drives our car from our inputs (see
//! `shadow`) and is in charge of it; our game drives it too, at once, so the driving never
//! waits for the server. Every step's input and our car's state after it are kept; when
//! the server's state of our car for a step comes and differs from ours, ours takes it up
//! and the steps since are driven again from the inputs kept, meeting the other cars as
//! they are as of each step (as the first time: see `client::meet_time`). Driven alike,
//! the two agree to the bit, so that only happens where the server knew more (other cars
//! it met, where they really were).
//!
//! While the server has our car (the rescue helicopter carrying it, or held while we watch another: `Yours::taken`), we
//! neither drive nor predict it: it's shown as the server sends it (`client::spectate`),
//! until the server gives it back as a move. While it's carried its gauges are the server's
//! car's: every state of it that comes is loaded into ours but for where it is
//! (`Car::load_inside`). Where the server starts or moves our car (a
//! car built anew, on joining, to an event's spots and back, filled up, run on a dyno), it
//! says so with the state (`Yours::moved`), which is then taken up whatever we had. Our
//! first car is built from that state (`Prediction::start`): before it, we have none.
//! Nothing our game does to the car outside the simulation counts: the server's next
//! state undoes it.
//!
//! On a streamed map (`net::map_stream`) our car steps only where the map round it is
//! here (`Terrain::settled` within `map_stream::HOLD`): elsewhere it holds, neither driven
//! nor simulated here (`car::ServerDriven`, by `client::spectate`), the server's states
//! loaded as they come (our inputs still go to the server, which drives it). Once the map
//! is there, the server's latest state is driven on with our inputs since, as at the start.

use std::collections::VecDeque;

use bevy::prelude::*;

use super::Connection;
use super::client::{SolidCars, Status, meet_again, others_at, trains_at, wakes_at};
use super::protocol::Yours;
use crate::car::{Car, Correction, DriverInput, Spectating, StepInput, Taken};
use crate::looks::Ghost;
use crate::sim::{STEP, step_car};
use crate::snapshot;
use crate::terrain::Terrain;

/// Steps of inputs and states kept (two seconds: the server's word comes within a round
/// trip and its margin).
const KEPT: usize = 240;
/// The most steps taking up the server's state drives again in a frame (1.8 s; a cap,
/// user's decision). Past it the server's state is taken as it is, our car where the
/// server had it that many steps back and the steps since forgotten (the server's
/// states of those aren't compared; its next ones after correct our car as any). Not
/// lower: a correction a round trip back is driven again whatever the way, and after a
/// wifi stall of 1.5 s some 200 steps (`over_bad_wifi_the_server_keeps_correcting_our_car`,
/// `a_way_getting_quicker_moves_the_offset_without_pulling_our_car_back`: 90 at 250 ms
/// each way); taken as they were, those put our car seconds back. What keeps a slow frame
/// from making the next one slower is the cap on the frame's own steps
/// (`client::MOST_FRAME`): a correction's steps follow the round trip, not the frames.
pub(super) const MOST_REPLAYED: usize = 216;
/// How often corrections are logged (s).
const REPORT: f64 = 10.0;

/// Our car's prediction (see the module's docs).
#[derive(Resource, Default)]
pub struct Prediction {
    /// Each step's number, input and our car's state after it, the latest last.
    history: VecDeque<(u32, DriverInput, Vec<u8>)>,
    /// The server's latest state of our car, and how many of its moves we took up.
    pub(super) yours: Option<Yours>,
    moved: u32,
    /// Where the server's latest state of our car has it (for the map's streaming).
    told_at: Option<Vec3>,
    /// Held: the map round our car isn't here (see the module's docs).
    holding: bool,
    report: Report,
}

#[derive(Default)]
struct Report {
    since: f64,
    /// States from the server that agreed with ours, and ones that didn't, and how far
    /// the farthest correction moved our car (m).
    agreed: usize,
    corrected: usize,
    farthest: f32,
    /// States not compared: while nobody's at the wheel, for a step we no longer keep (or
    /// never had), not loading into our car.
    away: usize,
    unkept: usize,
    unloaded: usize,
    /// States taken as they were, the steps since too many to drive again
    /// (`MOST_REPLAYED`).
    snapped: usize,
    /// Our step and the step of the server's latest state then.
    step: Option<u32>,
    their_step: Option<u32>,
}

impl Prediction {
    /// Forgets the steps kept: they were another car's (ours was built anew).
    pub fn forget(&mut self) {
        self.history.clear();
    }

    /// As it starts (off a server: see `client::Leave`).
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn is_fresh(&self) -> bool {
        self.history.is_empty() && self.yours.is_none() && self.moved == 0
    }

    /// Whether the server's state of our car is here to be taken up.
    pub(super) fn told(&self) -> bool {
        self.yours.is_some()
    }

    /// The server's state of our car came.
    pub(super) fn heard(&mut self, yours: Yours) {
        if let Some(at) = Car::position_in(&yours.state) {
            self.told_at = Some(at);
        }
        self.yours = Some(yours);
    }

    /// Where the server's latest state of our car has it.
    pub fn told_at(&self) -> Option<Vec3> {
        self.told_at
    }

    /// Whether our car holds where the streamed map isn't here round it.
    pub fn holding(&self) -> bool {
        self.holding
    }

    /// Our car holds from now on (see the module's docs).
    fn hold(&mut self) {
        if !self.holding {
            info!("Our car holds: the map round it isn't here yet");
        }
        self.holding = true;
        self.history.clear();
    }

    /// Our car built as `setup` where and as the server's latest state has it, when we
    /// have none yet: the server started it and said so. Driven on from that state's step
    /// with our `inputs` since (by step, as sent), like any move taken up, so it's where
    /// the server will have it for our step now. None if the state isn't such a car's.
    pub(super) fn start(
        &mut self,
        setup: crate::car::CarSetup,
        inputs: impl Iterator<Item = (u32, DriverInput)>,
        terrain: &Terrain,
    ) -> Option<Car> {
        let yours = self.yours.take()?;
        let mut car = Car::new(setup, Vec3::ZERO, Quat::IDENTITY);
        if !snapshot::load(&mut car, &yours.state) {
            return None;
        }
        self.moved = yours.moved;
        self.holding = false;
        self.history.clear();
        for (step, input) in since(inputs, yours.step) {
            car.in_scene(input.away);
            car.drive(&input, STEP);
            step_car(&mut car, terrain, STEP);
            self.history.push_back((step, input, snapshot::save(&car)));
        }
        car.knocks = default();
        Some(car)
    }

    /// How far the farthest correction since the last log moved our car (m; for tests).
    #[cfg(test)]
    pub fn farthest(&self) -> f32 {
        self.report.farthest
    }

    /// How many of the server's states were taken as they were since the last log, too
    /// far back to drive the steps since again (for tests).
    #[cfg(test)]
    pub fn snapped(&self) -> usize {
        self.report.snapped
    }

    /// How many of the server's starts and moves of our car we took up.
    pub fn moves(&self) -> u32 {
        self.moved
    }

    /// How many of the server's states differed from ours, of how many compared, since
    /// the last log (for tests).
    #[cfg(test)]
    pub fn corrections(&self) -> (usize, usize) {
        let report = &self.report;
        (report.corrected, report.corrected + report.agreed)
    }
}

/// At the end of a step: our car's state kept with the step's input.
pub fn note_step(
    mut prediction: ResMut<Prediction>,
    step: Res<StepInput>,
    spectating: Option<Res<Spectating>>,
    mut cars: Query<&mut Car>,
) {
    if spectating.is_some_and(|s| s.0.is_some()) || prediction.holding {
        return;
    }
    let Ok(car) = cars.single_mut() else {
        return;
    };
    let prediction = &mut *prediction;
    // (Into the oldest's bytes, once there are as many as are kept.)
    let mut state = Vec::new();
    if prediction.history.len() >= KEPT
        && let Some((.., oldest)) = prediction.history.pop_front()
    {
        state = oldest;
    }
    snapshot::save_into(&*car, &mut state);
    prediction.history.push_back((step.step, step.input, state));
    while prediction.history.len() > KEPT {
        prediction.history.pop_front();
    }
}

/// Takes up the server's latest state of our car if it differs from ours for its step,
/// driving the steps since again. Not while nobody's at the wheel (in a shop's scene),
/// unless the server moved it: there the server's states aren't ones our game can drive
/// on from. On a dyno they're the car's on the rollers, which isn't stepped on the road
/// (ours stands; the run's end comes as a move); and a shop shows settings on our car
/// that the server's car hasn't got yet (`shops::set`: its states would be loaded into a
/// car set otherwise, until it starts the car built so, a move). Everything the server
/// does to a car in a shop comes as a move. While the server has the car, notes that (and
/// what it says about it) and, carried, takes up what its gauges show.
pub fn reconcile(
    mut prediction: ResMut<Prediction>,
    connection: Res<Connection>,
    (step, mut spectating): (Res<StepInput>, Option<ResMut<Spectating>>),
    (terrain, time, fixed): (Res<Terrain>, Res<Time<Real>>, Res<Time<Fixed>>),
    (mut correction, barriers): (Option<ResMut<Correction>>, Res<crate::sim::Barriers>),
    (mut cars, remote): (Query<(&mut Car, Has<Ghost>)>, SolidCars),
    (railway, rings, mut scratch): (
        Option<Res<crate::rail::Railway>>,
        Option<Res<super::map_stream::Rings>>,
        Local<Replaying>,
    ),
) {
    let prediction = &mut *prediction;
    log(&mut prediction.report, time.elapsed_secs_f64());
    let hold = rings.map_or(super::map_stream::HOLD, |rings| rings.hold);
    let unsettled = |at: Option<Vec3>| at.is_some_and(|at| !terrain.settled(at.xz(), hold));
    let Some(yours) = prediction.yours.take() else {
        // Our car on its way off the map here (between the server's states): held.
        let ours = cars.single().ok().map(|(car, _)| car.body.position);
        let away = spectating.as_deref().is_some_and(|s| s.0.is_some());
        if !prediction.holding && !away && unsettled(ours) {
            prediction.hold();
        }
        return;
    };
    let report = &mut prediction.report;
    report.step = Some(step.step);
    report.their_step = Some(yours.step);
    if !matches!(connection.status, Status::Joined { .. }) {
        return;
    }
    if let Some(spectating) = spectating.as_deref_mut()
        && spectating.0 != yours.taken
    {
        spectating.0.clone_from(&yours.taken);
    }
    if let Some(taken) = &yours.taken {
        prediction.history.clear();
        // (One that doesn't load is of a car we haven't got yet: with its next state.)
        if matches!(taken, Taken::Rescued(_))
            && let Ok((mut car, _)) = cars.single_mut()
        {
            car.load_inside(&yours.state);
        }
        return;
    }
    let moved = yours.moved != prediction.moved;
    // Where the map isn't here round it (where the server has it, or ours; a map read
    // whole always is): held, the server's state taken as it comes; once it is, driven on
    // from the server's.
    let ours = cars.single().ok().map(|(car, _)| car.body.position);
    if unsettled(Car::position_in(&yours.state)) || (!prediction.holding && unsettled(ours)) {
        prediction.hold();
        let Ok((mut car, _)) = cars.single_mut() else {
            return;
        };
        let (was, turned) = (car.body.position, car.body.rotation);
        if snapshot::load(&mut *car, &yours.state) {
            prediction.moved = yours.moved;
            if let Some(correction) = correction.as_deref_mut() {
                correction.moved(&car, was, turned);
            }
        }
        return;
    }
    if prediction.holding {
        let Ok((mut car, _)) = cars.single_mut() else {
            return;
        };
        let (was, turned) = (car.body.position, car.body.rotation);
        if !snapshot::load(&mut *car, &yours.state) {
            return;
        }
        info!("Our car drives on: the map round it is here");
        prediction.holding = false;
        prediction.moved = yours.moved;
        prediction.history.clear();
        let knocks = car.knocks;
        for (kept, input) in since(connection.inputs(), yours.step) {
            car.in_scene(input.away);
            car.drive(&input, STEP);
            step_car(&mut car, &terrain, STEP);
            (prediction.history).push_back((kept, input, snapshot::save(&*car)));
        }
        car.knocks = knocks;
        if let Some(correction) = correction.as_deref_mut() {
            correction.moved(&car, was, turned);
        }
        return;
    }
    if !moved && step.input.away {
        prediction.report.away += 1;
        return;
    }
    // Ours for the same step.
    let i = (prediction.history.iter()).position(|(kept, ..)| *kept == yours.step);
    if !moved && i.is_some_and(|i| prediction.history[i].2 == yours.state) {
        prediction.report.agreed += 1;
        return;
    }
    if !moved && i.is_none() {
        prediction.report.unkept += 1;
        return;
    }
    let Ok((mut car, ghost)) = cars.single_mut() else {
        return;
    };
    let (was, turned) = (car.body.position, car.body.rotation);
    if !snapshot::load(&mut *car, &yours.state) {
        // (A car the server moved that we haven't got yet, a lent one: again with its next
        // state.)
        if !moved {
            prediction.report.unloaded += 1;
        }
        return;
    }
    if moved {
        prediction.moved = yours.moved;
    }
    // The steps we kept after the server's, driven again from its state (a move from
    // before what we kept: all of them; from after: none).
    let later = match i {
        Some(i) => {
            prediction.history[i].2 = yours.state;
            i + 1
        }
        None => {
            let after = |kept: u32| super::steps_after(kept, yours.step) > 0;
            (prediction.history.iter())
                .position(|(kept, ..)| after(*kept))
                .unwrap_or(prediction.history.len())
        }
    };
    if later == prediction.history.len() {
        prediction.history.clear();
    }
    // Too many to drive again this frame: the server's state as it is.
    if prediction.history.len().saturating_sub(later) > MOST_REPLAYED {
        prediction.history.clear();
        prediction.report.snapped += 1;
        if let Some(correction) = correction.as_deref_mut() {
            correction.moved(&car, was, turned);
        }
        return;
    }
    // (The crashes were heard as the steps were first driven.)
    let knocks = car.knocks;
    let heard = connection.server_time(super::stamp(&time, &fixed));
    // (None when the history was just cleared: `later` was its length.)
    let _span = crate::profile_span!(
        "replay",
        steps = prediction.history.len().saturating_sub(later)
    );
    for (step, input, kept) in prediction.history.iter_mut().skip(later) {
        car.in_scene(input.away);
        car.drive(input, STEP);
        // In the wakes the server has for the step (as `client::find_wakes`).
        let air = if ghost || input.away {
            crate::sim::Air::CLEAR
        } else {
            let wakes = &mut scratch.wakes;
            wakes_at(&connection, *step, wakes);
            let others = wakes.iter().map(|(body, hull)| (body, hull));
            crate::sim::slipstream::air((&car.body, &car.setup.hull), others)
        };
        crate::sim::step_car_in(&mut car, &terrain, barriers.get(), air, STEP);
        if let Some(heard) = heard.filter(|_| !ghost) {
            let others = &mut scratch.others;
            others_at(&connection, (*step, heard), &remote, others);
            if let Some(railway) = railway.as_deref() {
                trains_at(&connection, &terrain, railway, *step, others);
            }
            meet_again(&mut car, others);
        }
        snapshot::save_into(&*car, kept);
    }
    car.knocks = knocks;
    if let Some(correction) = correction.as_deref_mut() {
        correction.moved(&car, was, turned);
    }
    // (A move isn't a correction.)
    if !moved {
        let report = &mut prediction.report;
        report.corrected += 1;
        report.farthest = report.farthest.max(was.distance(car.body.position));
    }
}

/// What the steps driven again meet, kept from one to the next (their room reused).
#[derive(Default)]
pub struct Replaying {
    wakes: Vec<(
        crate::physics::rigid_body::RigidBody,
        crate::physics::collision::Obb,
    )>,
    others: Vec<(
        super::protocol::CarId,
        crate::physics::rigid_body::RigidBody,
        crate::physics::collision::Obb,
    )>,
}

/// Our `inputs` (by step, as sent) after the server's state's `step`, to drive on from it
/// with: none if there are more than `MOST_REPLAYED` (the state taken as it is).
fn since(inputs: impl Iterator<Item = (u32, DriverInput)>, step: u32) -> Vec<(u32, DriverInput)> {
    let after: Vec<_> = inputs
        .filter(|(kept, _)| super::steps_after(*kept, step) > 0)
        .collect();
    if after.len() > MOST_REPLAYED {
        Vec::new()
    } else {
        after
    }
}

fn log(report: &mut Report, now: f64) {
    if now - report.since < REPORT {
        return;
    }
    if report.corrected > 0 {
        info!(
            "Last {REPORT} s: the server corrected our car {} times (agreed {} times), \
             moving it up to {:.2} m",
            report.corrected, report.agreed, report.farthest
        );
    }
    if report.snapped > 0 {
        warn!(
            "Last {REPORT} s: {} of the server's states of our car taken as they were, more \
             than {MOST_REPLAYED} steps since to drive again",
            report.snapped
        );
    }
    let ignored = report.away + report.unkept + report.unloaded;
    if ignored > 0 {
        warn!(
            "Last {REPORT} s: {ignored} of the server's states of our car not compared: {} \
             while away, {} for steps not kept (we're at {:?}, the last came for {:?}), {} \
             that didn't load into our car",
            report.away, report.unkept, report.step, report.their_step, report.unloaded
        );
    }
    *report = Report {
        since: now,
        ..Report::default()
    };
}
