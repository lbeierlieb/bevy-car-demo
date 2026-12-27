//! A player's side: say hello, send the driver's inputs (the server drives our car from
//! them, see `predict`) and what's asked of shops, and show the cars the server sends, the traffic's
//! and the other players' alike, as `RemoteCar`s: entities with their `Looks` and
//! `Motion` (so they're drawn and heard like any car) and the name they show, if any
//! (`Tag`), where they are by now: carried on from their latest state (dead reckoning),
//! turning as they turned and speeding up or slowing down as they did between their last
//! two states (`predict`). What's drawn closes on that smoothly (`Drawn`), so a new state
//! that disagrees doesn't make a car jump, and stands on the ground as the latest state
//! did (`seat`): the body's motion on its springs isn't carried on (`turning`). A car only pushes itself off a remote car; the
//! other player's game (or the server, for traffic) does the same on their side. On a
//! server there's no traffic of our own: the server's comes as remote cars.
//!
//! Our own car runs ahead of the server (our inputs reach it just in time for each step,
//! see `predict`), so the remote cars are carried on to when the server drives the step
//! our car is at, not just to the latest the server's word could have come by (a round
//! trip earlier): that's where our car meets them on the server (`Connection::step_time`).
//! A car rear-ending a steadily driving one so meets it here where it does there.
//! The other players the server puts on our map are kept apart from all that
//! (`Connection::on_map`), and so is the chat (`Connection::chat`).

use crate::maths;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use bevy::prelude::*;

use super::link::Link;
use super::predict::Prediction;
use super::protocol::{
    CarId, CarState, MapPlayer, NameTag, PROTOCOL, PlayerId, SERVER, ToClient, ToServer, clean_chat,
};
use super::wire::{decode_with, encode};
use super::{Arrival, ClockOffset, now};
use crate::car::{Car, DriverInput, ServerDriven, Spectating, StepInput, heading};
use crate::catalogue::{Current, Shared};
use crate::events::Listed;
use crate::heli::HeliPose;
use crate::looks::{Bulk, Ghost, Looks, Motion, Moving, Rig, Tint, WheelMotion};
use crate::owned::OwnedView;
use crate::physics::collision::Obb;
use crate::physics::engine::maps::EngineMaps;
use crate::physics::rigid_body::RigidBody;
use crate::rail::Railway;
use crate::shops::Shop;
use crate::sim;
use crate::spec::CarSpec;
use crate::terrain::Terrain;

/// How long a car is carried on past its latest state; then it's held there (s). More
/// than the time between states far away (3 a second), and a lost one, plus a round trip
/// (cars are carried on to when the server drives our latest step).
const PREDICT: f64 = 0.8;
/// How many steps from the latest the server told us of when it drove it we work out
/// when it drives others (two seconds; it tells ten times a second).
const TIMELINE_REACH: i32 = 240;
/// How far ahead of the latest the server's word could have come by our steps run, by the
/// server's clock (s): a round trip and a margin, give or take the clocks' jitter.
const AHEAD: std::ops::RangeInclusive<f64> = -0.1..=1.0;
/// How much faster or slower than real time the time remote cars are shown as of runs
/// while it follows the server's timeline of our steps (see `Connection::slew_lead`),
/// and how far off that it's taken up at once (s).
const SLEW: f64 = 0.15;
const LEAD_SNAP: f64 = 0.25;
/// How quickly what's drawn of a car closes on where it's predicted to be (s, the time
/// constant).
const SMOOTHING: f32 = 0.1;
/// Further than this from where it's predicted to be, a car is drawn there at once (m).
const SNAP: f32 = 5.0;
/// How a car turns as it's carried on is how it turned (`yaw_between`) since its earliest
/// state at most `TURN_SPAN` before its latest (s: a few states near), else since the one
/// before if that's at most `TURN_WINDOW` before (more than between states far away, 3 a
/// second); after a gap, or from its first state, it's its latest's own turn.
const TURN_SPAN: f64 = 0.12;
const TURN_WINDOW: f32 = 0.4;
/// Two states further from each other than their velocities say (m, see `went_on`) are
/// apart by a move, not how the car went (a crash between states far away may look so:
/// then it goes on as its latest state alone).
const MOST_JUMP: f32 = 1.0;
/// The most acceleration believed from two states (m/s²): more is a crash, which doesn't
/// go on.
const MOST_ACCELERATION: f32 = 15.0;
/// A car pitching and rolling slower than `SPRINGS` (rad/s) is taken to be moving on its
/// springs, which isn't carried on (see `turning`); faster than `TUMBLING`, to be
/// tumbling, which is; in between, some of each. (Braking hard, a body dives at up to
/// 0.4 rad/s.)
const SPRINGS: f32 = 1.0;
const TUMBLING: f32 = 2.5;
/// How quickly a car's stance as drawn (its wheels' travel, its tires' height over the
/// ground) closes on its latest state's (s, the time constant): states come 30 times a
/// second at best.
const STANCE_SMOOTHING: f32 = 0.05;
/// A car stands on its wheels (and is drawn standing on the ground, see `seat`) while the
/// lowest point of each tire is within this of the ground (m; a loaded tire is pressed
/// 1–2 cm into it), and its roof is up (the y of its upright axis at least `UPRIGHT`).
const STANDING: f32 = 0.1;
const UPRIGHT: f32 = 0.7;
/// Seating a car on the ground moves it at most this far and turns it at most this much
/// (m, rad): past that the ground isn't what it stood on (the edge of a bridge).
const MOST_SEAT: (f32, f32) = (0.5, 0.3);
/// Cars within this of ours are seated on the ground (m): further off nobody sees their
/// wheels.
const SEAT_RANGE: f32 = 250.0;
/// A car not heard of for this long is gone (should the server's word be lost) (s).
const GONE: f64 = 2.0;
/// What we've been told of a car (its looks and name) is kept this long after it was
/// last heard of (s): the server tells it again when the car comes back into range.
const FORGET: f64 = 30.0;
/// States kept per car: the last two give the acceleration, a scripted car is shown
/// between them (a third of a second near, at 30 a second).
const KEPT: usize = 12;
/// How long before the latest the server's word could have come a scripted car is shown
/// (`CarState::scripted`): three states near, so it's always between two.
const SCRIPTED_DELAY: f64 = 0.1;
/// How far past its latest state a scripted car is carried on, should none come (s).
const SCRIPTED_AHEAD: f64 = 0.1;
/// A player on the map is carried on along their way for this long past where they were
/// last sent (once a second), and gone when not sent for this long (s).
const MAP_PREDICT: f64 = 1.5;
const MAP_GONE: f64 = 3.0;
/// Chat lines kept.
const CHAT_KEPT: usize = 50;
/// How often what `Report` gathered is logged (s).
const REPORT: f64 = 10.0;
/// A state this much past the quickest counts as late (s).
const LATE: f64 = 0.03;
/// Each message sends the inputs of the steps since the last one and this many before
/// them again (a few frames' worth, so a lost message or two loses none), at most
/// `MOST_INPUTS` (a slow frame runs many steps; a datagram holds about 80).
const INPUTS_AGAIN: u32 = 12;
const MOST_INPUTS: usize = 64;
/// How long what the server said to a request not done is shown (s).
const REFUSAL_SHOWN: f64 = 8.0;
/// How early (in steps, at the least) we keep our inputs coming to the server: our clock
/// runs a little faster or slower until they do (see `pace`).
const EARLY: f32 = 2.0;
/// How much faster or slower our clock runs per step our inputs come too late or too
/// early, and at most.
const PACE_GAIN: f64 = 0.004;
const MOST_PACE: f64 = 0.03;
/// Without word from the server for this long, our clock runs at its own pace (s).
const PACE_GONE: f64 = 1.0;
/// Our clock keeps the inputs early enough at the least over this long (s): over wifi
/// delivering in bursts, the server's word every quarter second is mostly from between
/// them.
const PACE_MEMORY: f64 = 2.0;
/// The most game time a frame may move on by (s): a tenth of a second, 12 steps (a cap,
/// user's decision: a slow frame never makes the next one slower by catching up more). Past
/// it the time is dropped: our steps fall behind, our inputs come late, the server moves our
/// offset back (driving the steps again) and its state corrects our car, a snap, as when
/// a correction is too long to drive again (`predict::MOST_REPLAYED`). (Bevy's own limit
/// is a quarter second. With a whole second, a slow frame on the web was followed by one
/// running every step it fell behind and a long correction after: each frame slower.)
const MOST_FRAME: f64 = 0.1;

pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                receive,
                follow_timeline,
                super::map_stream::stream_map,
                take_your_car,
                take_retune,
                take_adjusted,
                super::predict::reconcile,
                pace,
                dress_cars,
                send,
                // (Ordered: `move_cars` makes a car a ghost or not, `remove_cars` may
                // despawn it.)
                move_cars,
                remove_cars,
                tint_cars,
                spectate,
                follow_trip,
            )
                .chain()
                .after(crate::looks::show_cars)
                .in_set(crate::car::Placed)
                .run_if(resource_exists::<Connection>),
        )
        .init_resource::<StepInput>()
        .init_resource::<Prediction>()
        .init_resource::<WantsGhost>()
        .init_resource::<GhostPlayers>()
        // After `take_your_car`, which may despawn our car (the Ghost would meet it gone),
        // and after all that says whether we want it (`Wishing`).
        .add_systems(
            Update,
            haunt.after(take_your_car).after(Wishing).before(send),
        )
        .add_systems(PreUpdate, forget_cars)
        .add_systems(
            FixedUpdate,
            (
                record_input
                    .after(crate::car::take_input)
                    .before(crate::car::drive),
                find_wakes
                    .after(crate::car::drive)
                    .before(crate::sim::simulate),
                (place_bodies, push_off_remote_cars)
                    .chain()
                    .after(crate::sim::simulate),
            )
                .run_if(resource_exists::<Connection>),
        )
        .add_systems(
            FixedLast,
            super::predict::note_step.run_if(resource_exists::<Connection>),
        );
        app.init_schedule(Leave)
            .configure_sets(
                Leave,
                (Leaving::Shop, Leaving::Out, Leaving::Gone, Leaving::Reset).chain(),
            )
            .add_systems(First, run_leave)
            .add_systems(Leave, drop_session.in_set(Leaving::Gone))
            .add_systems(
                Leave,
                (
                    reset::<Prediction>,
                    reset::<StepInput>,
                    reset::<WantsGhost>,
                    reset::<GhostPlayers>,
                    reset::<Spectating>,
                    reset::<crate::car::Held>,
                    reset::<crate::car::Presses>,
                    reset::<crate::car::Correction>,
                    reset::<crate::sim::Barriers>,
                    reset::<crate::sim::Wakes>,
                    reset::<crate::sim::AirMet>,
                )
                    .in_set(Leaving::Reset),
            );
    }
}

/// Leaving the server: the central menu's Quit, giving up joining. Everything of the session goes in one go, at the start of the frame after
/// `leave` asked for it (`run_leave`, in `First`): no command of any system is pending
/// then, and every system after sees the world without it, so nothing touches an entity
/// gone (see "Server authority"). The plugins add what they hold to this schedule:
/// `Leaving::Shop` out of the shop we were at, `Leaving::Out` what needs the connection or
/// our car to go (the shops' scenes left),
/// `Leaving::Gone` the connection and the cars (`drop_session`), `Leaving::Reset` the
/// resources put back as before the first join (`reset`). What isn't reset is what the
/// start had too or what systems clear without a connection (the shops' and events'
/// markers, the event view's things, name tags); the map stays the server's until the
/// next join switches to that server's.
#[derive(bevy::ecs::schedule::ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Leave;

/// The order within `Leave`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Leaving {
    Shop,
    Out,
    Gone,
    Reset,
}

/// `leave` was asked for.
#[derive(Resource)]
struct LeaveAsked;

/// Leaves the server at the start of the next frame (see `Leave`).
pub fn leave(commands: &mut Commands) {
    commands.insert_resource(LeaveAsked);
}

fn run_leave(world: &mut World) {
    if world.remove_resource::<LeaveAsked>().is_some() {
        world.run_schedule(Leave);
    }
}

/// Off the server: the connection closed (dropped),
/// our car and the cars it sent gone, its catalogue forgotten.
fn drop_session(world: &mut World) {
    if let Some(mut connection) = world.remove_resource::<Connection>() {
        connection.close();
        info!("Left the server");
    }
    let cars: Vec<Entity> = (world.query_filtered::<Entity, Or<(With<Car>, With<RemoteCar>)>>())
        .iter(world)
        .collect();
    for car in cars {
        world.despawn(car);
    }
    world.remove_resource::<crate::catalogue::Current>();
}

/// Puts a resource back as it starts, if it's there (in `Leave`).
pub fn reset<T: Resource<Mutability = bevy::ecs::component::Mutable> + Default>(
    resource: Option<ResMut<T>>,
) {
    if let Some(mut resource) = resource {
        *resource = T::default();
    }
}

/// How many entities there are of each kind (the names of their components, sorted;
/// resources, which are entities too, left out): for telling that leaving left nothing
/// behind (the tests, `shot`'s `CENSUS`).
pub fn census(world: &World) -> BTreeMap<String, usize> {
    let mut kinds = BTreeMap::new();
    for archetype in world.archetypes().iter().filter(|a| !a.is_empty()) {
        let mut names: Vec<String> = (archetype.components().iter())
            .filter_map(|&id| world.components().get_name(id))
            .map(|name| name.shortname().to_string())
            .collect();
        if names.iter().any(|name| name == "IsResource") {
            continue;
        }
        names.sort();
        *kinds.entry(names.join(" ")).or_default() += archetype.len() as usize;
    }
    kinds
}

/// Builds the car the server said ours is now: in place of the car we have (where it is,
/// keeping the driver's settings; the server starts its copy where it's to go and says
/// so, `Yours::moved`), or, with none, once the server has started it and said where
/// (`Prediction::start`): the game never puts a car anywhere itself, so till then there's
/// none (as for a player without one; our inputs go to the server meanwhile, which starts
/// the car when they come). Without a car (`Connection::carless`), ours goes.
fn take_your_car(
    mut commands: Commands,
    mut connection: ResMut<Connection>,
    mut prediction: ResMut<Prediction>,
    (terrain, rings): (Res<Terrain>, Option<Res<super::map_stream::Rings>>),
    mut cars: Query<(Entity, &mut Car)>,
) {
    if connection.carless.is_some() {
        if let Ok((entity, _)) = cars.single() {
            commands.entity(entity).despawn();
            prediction.forget();
        }
        return;
    }
    let Some(spec) = connection.your_car.take() else {
        return;
    };
    let ours = cars.single().ok();
    if ours.is_some_and(|(_, car)| CarSpec::of(&car.setup) == spec) {
        return;
    }
    let maps = match crate::workshop::maps_for(&spec.parts) {
        Some(maps) => maps,
        None => {
            // From the server; till then the car waits.
            let hardware = spec.parts.hardware();
            connection.ask_maps(crate::physics::engine::maps::fingerprint(&hardware));
            connection.your_car = Some(spec);
            return;
        }
    };
    if ours.is_none() && !prediction.told() {
        connection.your_car = Some(spec);
        return;
    }
    // On a streamed map, placed only once the map round it is here (`map_stream`).
    let hold = rings.map_or(super::map_stream::HOLD, |rings| rings.hold);
    if ours.is_none()
        && let Some(at) = prediction.told_at()
        && !terrain.settled(at.xz(), hold)
    {
        connection.your_car = Some(spec);
        return;
    }
    let setup = spec.setup_with(maps);
    prediction.forget();
    match cars.single_mut() {
        Ok((_, mut car)) if car.setup.build == setup.build => {
            let rebuilt = car.rebuilt(setup);
            *car = rebuilt;
        }
        Ok((entity, car)) => {
            // The body and wheels are the old entity's children: a new car takes its place.
            let (at, yaw) = (car.body.position, heading(car.body.rotation));
            let mut new = Car::spawn_at(setup, &terrain, at.x, at.z, yaw);
            new.keep_settings(&car);
            new.drivetrain.neutral();
            commands.entity(entity).despawn();
            commands.spawn((
                Transform::from_translation(new.body.position),
                Visibility::default(),
                new,
            ));
        }
        Err(_) => match prediction.start(setup, connection.inputs.iter().copied(), &terrain) {
            Some(car) => {
                commands.spawn((
                    Transform::from_translation(car.body.position),
                    Visibility::default(),
                    car,
                ));
            }
            // (A state of another car, one we had before: the next is this one's.)
            None => connection.your_car = Some(spec),
        },
    }
}

/// Our car's ECU as the server put it after a tune from the laptop (`ToClient::Retuned`):
/// on our car as it drives, nothing else changed (the server's states from then on run it,
/// so the prediction catches up with the server's word like after any difference).
fn take_retune(mut connection: ResMut<Connection>, mut cars: Query<&mut Car>) {
    let Some(ecu) = connection.retuned.take() else {
        return;
    };
    if let Ok(mut car) = cars.single_mut() {
        car.setup.engine.build.ecu = ecu;
    }
}

/// Our car's seat and mirrors as the server set them (`ToClient::Adjusted`).
fn take_adjusted(mut connection: ResMut<Connection>, mut cars: Query<&mut Car>) {
    if connection.adjusted.is_empty() {
        return;
    }
    let adjusted = std::mem::take(&mut connection.adjusted);
    if let Ok(mut car) = cars.single_mut() {
        for (path, knob, value) in adjusted {
            car.setup.adjust(&path, knob, value);
        }
    }
}

/// Where the connection to the server stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Said hello, waiting for an answer.
    Joining,
    Joined {
        you: PlayerId,
    },
    Refused(String),
    /// Couldn't join, or the server went away: why.
    Lost(String),
}

/// A line in the chat.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLine {
    /// Who wrote it (as they were called then), or nobody for the server's own lines.
    pub from: Option<String>,
    pub text: String,
    /// When it came (on `Time<Real>`, s).
    pub at: f64,
}

/// The connection to a server, while playing on one.
#[derive(Resource)]
pub struct Connection {
    link: Box<dyn Link>,
    pub status: Status,
    /// Everyone on the server but us, by number.
    pub players: BTreeMap<PlayerId, String>,
    /// The AI players there (a race's AI drivers, a drag race's opponent), by number:
    /// not players to list, but named on the map.
    pub bots: BTreeMap<PlayerId, String>,
    /// Everyone's round trip to the server (ms), ours too, as last sent.
    pub pings: HashMap<PlayerId, u16>,
    /// Our name.
    pub name: String,
    /// Whether the server has chat on, and the latest lines, oldest first.
    pub chat_on: bool,
    pub chat: VecDeque<ChatLine>,
    /// The shops on the map, as the server told.
    pub shops: Vec<Shop>,
    /// Our car's number, as the server told.
    pub car: Option<CarId>,
    /// The events on the map, likewise.
    pub events: Vec<Listed>,
    /// Where quick travel goes, likewise; and where we asked it to fly our car, until
    /// refused or set down there (the map is fetched round it meanwhile, as round a
    /// `map_stream::Lookouts` place; `menu::travel` lets go of it).
    pub travel: Vec<crate::travel::TravelPoint>,
    pub trip: Option<Vec2>,
    /// Where our car stood when the trip started (`travel::show::follow_trip` sets it), and
    /// whether we've told the server we have the map round the point (`ToServer::TripReady`).
    pub trip_from: Option<Vec2>,
    pub trip_ready: bool,
    /// The rocket's model (its fingerprint, told with the travel points; 0 before).
    pub rocket: u64,
    /// What we're shown of the round we're in (`events::view`), as the server last told.
    pub view: Option<crate::events::view::View>,
    /// Our acts on the view's menus and the edits they keep shown until acked.
    pub acks: crate::events::menus::Acks,
    /// Whom we watch (see `following`), and who watches us.
    pub following: Option<super::following::Following>,
    pub watchers: BTreeSet<PlayerId>,
    /// What's to be said about watching (started, refused, over, someone watching us),
    /// and when it was told (s).
    pub watch_notice: Option<(String, f64)>,
    /// Who's in which event's round (its place in `events`).
    pub busy: HashMap<PlayerId, u16>,
    /// The car hunt's helicopter, as the server last told, and when that came (s, on
    /// `Time<Real>`).
    pub hunt_heli: Option<(HeliPose, f64)>,
    /// What the server said putting us in the garage park's hall without a car
    /// (`ToClient::Carless`), until the hall shows it.
    pub carless_said: Option<String>,
    /// We have no car, and are in the hall of this garage park (its place in `shops`)
    /// until a car comes.
    pub carless: Option<u16>,
    /// The server's game clock (see `daytime`), on our `Time<Real>` (`now`), as last told.
    pub daytime: Option<super::daytime::GameClock>,
    /// The same on the server's timeline (what goes by the clock at a time of the
    /// server's: the trains, `crate::rail`).
    pub server_clock: Option<super::daytime::GameClock>,
    /// The weather where we are, as last told (`crate::weather`), with the game time on
    /// our `Time<Real>` and on the server's timeline.
    pub weather: Option<crate::weather::Known>,
    /// What the trains look like, as told.
    pub train: Option<crate::rail::TrainLooks>,
    /// The server's clock against ours (every state comes on it).
    clock: ClockOffset,
    /// Our latest step the server's word came for, and when the server drove it (its
    /// clock, s).
    timeline: Option<(u32, f64)>,
    /// How far past what's heard remote cars are shown as of (s, see `meet_time`), and
    /// when that was worked out (what was heard then): it follows the timeline's at a
    /// bounded rate (`slew_lead`).
    lead: Option<(f64, f64)>,
    /// What we've been told of each car (a state may overtake it, or come later).
    known: HashMap<CarId, Known>,
    /// The cars' states that came lately, as of our steps: the wakes our car meets (see
    /// `drafting`).
    wakes: super::drafting::Wakes,
    /// The tints the server says cars have (`ToClient::Tint`), our own car's too.
    pub tints: HashMap<CarId, crate::events::view::Rgba>,
    /// The body models of rigs we've asked the server for (`ToClient::Rig`).
    models_asked: HashSet<u64>,
    /// The other players the server shows on our map, and when each was heard of (s).
    map: HashMap<PlayerId, (MapPlayer, f64)>,
    /// When we last said we're still here (`Here`) (s).
    sent: f64,
    /// Our requests the server hasn't answered yet (`ToClient::Done`), the latest last, and
    /// the next one's number.
    unanswered: VecDeque<u32>,
    next_request: u32,
    /// Settings to ask once what's unanswered is answered (`set`).
    settings: Vec<crate::fitting::Work>,
    /// Our car as the server last said (built once our requests are all answered).
    server_spec: Option<CarSpec>,
    /// What cars and parts there are, as the server told us (none before it has).
    pub catalogue: Option<Shared>,
    /// The car the server said ours is now, until it's built (`take_your_car`).
    pub your_car: Option<CarSpec>,
    /// How many times it has said so: what's asked for that gives us a car (buying one) is
    /// done once it's one more, also when the car is just like the one we had.
    pub cars_told: u32,
    /// What we own besides our car, as the server last said, and why the last thing we
    /// asked of it wasn't done (with when that came, s on `Time<Real>`).
    pub owned: OwnedView,
    pub refused: Option<(String, f64)>,
    /// Which of our car's parts are in each other's way, and what would have been, had what we
    /// last asked been done.
    pub fit: crate::geometry::Fit,
    next_trial: u32,
    /// What was last tried out (`try_out`).
    trial: Option<Trial>,
    /// What's being laid of tube for us (its number), and what came of it (`lay`, `laid`).
    laying: Option<u32>,
    laid: Option<Result<crate::geometry::exhaust::making::Plan, String>>,
    /// What the shop that trades we're at has, as the server last said.
    pub stock: Option<crate::trade::Stock>,
    /// The offers at the marketplace, as the server last said.
    pub market: Option<crate::trade::Market>,
    /// Our saved tunes, as the server last said.
    pub tunes: Vec<crate::tunes::Tune>,
    /// Our car's ECU as the server put it after a tune from the laptop, until it's on our
    /// car (`take_retune`); and why the last such tune wasn't taken, if it wasn't, with when
    /// that came (s on `Time<Real>`).
    retuned: Option<crate::physics::engine::ecu::Ecu>,
    pub laptop_refused: Option<(String, f64)>,
    /// The seat's and mirrors' knobs the server set (`ToClient::Adjusted`), until they're on our car
    /// (`take_adjusted`); and why the last wasn't, with when.
    adjusted: Vec<(crate::fitting::Path, u8, f32)>,
    pub adjust_refused: Option<(String, f64)>,
    /// Where our ECU logs are, as the server last said, and when that came (s on
    /// `Time<Real>`).
    pub logging: crate::logs::LogStatus,
    pub logging_at: f64,
    /// The tune last loaded or saved at the dyno, named in the logs recorded since.
    pub tune_loaded: Option<String>,
    /// A saved log of ours coming from the server, and the last one that came (or why
    /// it didn't), by its number.
    pub log_fetch: Option<crate::logs::fetch::Fetch>,
    pub log_fetched: Option<(i64, Result<crate::logs::Log, String>)>,
    /// Engine maps asked the server for (by fingerprint), and those it hasn't got.
    maps_asked: HashSet<u64>,
    /// The server's answer to `bake_for` (the dyno's trial build): the maps for the
    /// hardware with that fingerprint, or why it won't bake them.
    pub baked_for: Option<(u64, Result<EngineMaps, String>)>,
    /// The server's answer to a run asked of the dyno (`ask_run`), until taken.
    pub dyno: Option<crate::dyno::rollers::DynoSaid>,
    /// The driver's latest inputs by step, the latest last, and the last step sent.
    inputs: VecDeque<(u32, DriverInput)>,
    inputs_sent: Option<u32>,
    /// How early our inputs came to the server lately (steps), and when it said (s), the
    /// latest last (`PACE_MEMORY`).
    early: VecDeque<(i16, f64)>,
    /// How the cars' states came lately, logged every `REPORT` seconds.
    report: Report,
    /// The account's password, until we're let in (to say hello again once we have the
    /// server's map).
    pub(super) password: String,
    /// The server's map coming over HTTP (`map_stream`), from `MapIs` with a URL on, and
    /// what a path the server gives for it is on (`map_stream::origin`; none: tests).
    pub(super) stream: Option<super::map_stream::Stream>,
    pub(super) origin: String,
}

/// How far new states landed from where the ones before predicted the cars, and how late
/// they came (for telling whether cars jump because of the server or the way here).
#[derive(Default)]
struct Report {
    since: f64,
    states: usize,
    /// The farthest a new state of a car near us (sent 10 times a second or more) was from
    /// its prediction (m), and whose.
    jump: (f32, CarId),
    /// The latest a state came, past the quickest (s).
    late: f64,
    /// States more than `LATE` past the quickest.
    late_count: usize,
}

/// What the server says to works tried out: why it would refuse them, what would hit what.
pub type Tried = (Option<String>, Vec<crate::geometry::Collision>);

/// Works tried out at a shop, and what came of it once it's known.
struct Trial {
    id: u32,
    works: Vec<crate::fitting::Work>,
    answer: Option<Tried>,
}

impl Connection {
    /// A new request's number, waiting for its answer.
    fn request(&mut self) -> u32 {
        let id = self.next_request;
        self.next_request = id.wrapping_add(1);
        self.unanswered.push_back(id);
        id
    }

    /// Asks the server for `works` on our car at the shop it's at (see `fitting`): the
    /// car comes back as the server has it then. What `set` still holds goes first.
    pub fn work(&mut self, works: Vec<crate::fitting::Work>) {
        if works.is_empty() {
            return;
        }
        // (Another car then: what was tried on this one is worth nothing.)
        self.trial = None;
        self.ask_settings();
        let id = self.request();
        self.say(&ToServer::Work { id, works });
    }

    /// What the server would say to `works` on our car at the shop it's at, nothing done: why it
    /// would refuse them, if it would, and what would hit what. None until it has answered; it's
    /// asked one thing at a time, so what a dialog shows may change while an answer is on its way.
    pub fn try_out(&mut self, works: &[crate::fitting::Work]) -> Option<&Tried> {
        let same = |trial: &Trial| trial.works == works;
        let busy = (self.trial.as_ref()).is_some_and(|trial| trial.answer.is_none());
        if !self.trial.as_ref().is_some_and(same) && !busy && !self.waiting() {
            let id = self.next_trial;
            self.next_trial = id.wrapping_add(1);
            let works = works.to_vec();
            self.say(&ToServer::Try {
                id,
                works: works.clone(),
            });
            self.trial = Some(Trial {
                id,
                works,
                answer: None,
            });
        }
        self.trial
            .as_ref()
            .filter(|trial| same(trial))?
            .answer
            .as_ref()
    }

    /// Asks the server to find a way for a part made of tube in our car, at the shop it's at.
    pub fn lay(&mut self, wanted: crate::geometry::exhaust::making::Wanted) {
        let id = self.next_trial;
        self.next_trial = id.wrapping_add(1);
        self.laid = None;
        self.laying = Some(id);
        self.say(&ToServer::Lay { id, wanted });
    }

    /// Whether the server hasn't answered that yet.
    pub fn laying(&self) -> bool {
        self.laying.is_some()
    }

    /// What came of it, once.
    pub fn laid(&mut self) -> Option<Result<crate::geometry::exhaust::making::Plan, String>> {
        self.laid.take()
    }

    /// Asks the server for settings of our car (`works`: knobs, paint, the tune) that a
    /// shop shows on it already, as a preview: at once if nothing's unanswered, else when
    /// the answer comes, each setting as last asked by then (a slider dragged asks every
    /// frame; the server builds the car anew for each request). The preview stays until
    /// everything is answered (`waiting`); then the car is the server's (`take_your_car`),
    /// whatever it took.
    pub fn set(&mut self, works: Vec<crate::fitting::Work>) {
        use crate::fitting::Work;
        for work in works {
            self.settings.retain(|asked| match (asked, &work) {
                (Work::Knob { at, knob, .. }, Work::Knob { at: a, knob: k, .. }) => {
                    (at, knob) != (a, k)
                }
                (Work::Paint { at, .. }, Work::Paint { at: a, .. }) => at != a,
                (Work::Tune(_), Work::Tune(_)) => false,
                _ => true,
            });
            self.settings.push(work);
        }
        if self.unanswered.is_empty() {
            self.ask_settings();
        }
    }

    /// Sends the settings `set` holds, if any.
    fn ask_settings(&mut self) {
        let works = std::mem::take(&mut self.settings);
        if !works.is_empty() {
            let id = self.request();
            self.say(&ToServer::Work { id, works });
        }
    }

    /// How many requests were sent so far.
    #[cfg(test)]
    pub(super) fn requests(&self) -> u32 {
        self.next_request
    }

    /// Whether requests of ours are still unanswered (or settings still to ask).
    pub fn waiting(&self) -> bool {
        !self.unanswered.is_empty() || !self.settings.is_empty()
    }

    /// Why the server didn't do what we last asked (or what it said about it), for
    /// `REFUSAL_SHOWN` seconds after it came (`now`: s on `Time<Real>`).
    pub fn refusal(&self, now: f64) -> Option<&str> {
        (self.refused.as_ref())
            .filter(|(_, at)| now - at < REFUSAL_SHOWN)
            .map(|(why, _)| why.as_str())
    }

    /// Asks the server to fly our car to the travel point `to` (its place in `travel`):
    /// refused, why comes as the `refusal`; taken up, the server has our car until it's set
    /// down there (`Yours::taken`).
    pub fn travel_to(&mut self, to: u16) {
        self.refused = None;
        // (Not while flying: the server refuses it, and the trip under way goes on.)
        if self.trip.is_none() || self.trip_from.is_none() {
            self.trip = self.travel.get(usize::from(to)).map(|point| point.at);
            (self.trip_from, self.trip_ready) = (None, false);
        }
        self.say(&ToServer::Travel { to });
    }

    /// Asks the server for the maps of the engine whose hardware has `fingerprint` (once);
    /// they're cached when they come (`workshop::at_hand`).
    pub fn ask_maps(&mut self, fingerprint: u64) {
        if self.maps_asked.insert(fingerprint) {
            self.say(&ToServer::Maps { fingerprint });
        }
    }

    /// Asks the server for the maps of our car's engine built of `parts` (only set
    /// otherwise: the dyno's trial), which it bakes if it hasn't got them; the answer
    /// comes in `baked_for` (and the maps are cached).
    pub fn bake_for(&mut self, parts: &crate::physics::engine::parts::Parts) {
        self.baked_for = None;
        self.say(&ToServer::BakeFor {
            parts: Box::new(parts.clone()),
        });
    }

    /// Asks the dyno our car is at for a run (the pull, or holding at `hold`). Works
    /// asked before it are done first, so the server runs the car so built. Its answer
    /// comes in `dyno`.
    pub fn ask_run(&mut self, hold: Option<crate::dyno::rollers::Hold>) {
        self.ask_settings();
        self.dyno = None;
        self.say(&ToServer::Dyno(crate::dyno::rollers::DynoAsk::Run { hold }));
    }

    /// Joins a server over `link` as `name` (a guest), playing on `terrain`'s map (the
    /// tests' players, on the server's whole map).
    #[cfg(test)]
    pub fn new(link: impl Link, name: &str, terrain: &Terrain) -> Self {
        Self::login(link, name, "", terrain)
    }

    /// Joins a server over `link` as `name` with `password` (an account's; empty: a guest),
    /// playing on `terrain`'s map (a streamed one is never taken for the server's: its
    /// groups were another session's). The tests' players; the game always `join`s.
    #[cfg(test)]
    pub fn login(link: impl Link, name: &str, password: &str, terrain: &Terrain) -> Self {
        let map = if terrain.is_streamed() {
            0
        } else {
            terrain.fingerprint
        };
        Self::hello(link, name, password, map, String::new())
    }

    /// Joins the server at `address` over `link` as `name` with `password`, on whatever
    /// map it has: told it (`MapIs`), the game fetches it from the server's map URL
    /// (`map_stream`, paths on `address`'s host) or, from a server without one, as the
    /// file.
    pub fn join(link: impl Link, name: &str, password: &str, address: &str) -> Self {
        let origin = super::map_stream::origin(address);
        Self::hello(link, name, password, 0, origin)
    }

    fn hello(link: impl Link, name: &str, password: &str, map: u64, origin: String) -> Self {
        let mut connection = Self {
            link: Box::new(link),
            status: Status::Joining,
            players: BTreeMap::new(),
            bots: BTreeMap::new(),
            pings: HashMap::new(),
            name: name.to_string(),
            chat_on: false,
            shops: Vec::new(),
            car: None,
            events: Vec::new(),
            travel: Vec::new(),
            trip: None,
            trip_from: None,
            trip_ready: false,
            rocket: 0,
            view: None,
            acks: default(),
            following: None,
            watchers: BTreeSet::new(),
            watch_notice: None,
            daytime: None,
            server_clock: None,
            weather: None,
            train: None,
            busy: HashMap::new(),
            hunt_heli: None,
            carless_said: None,
            carless: None,
            chat: VecDeque::new(),
            clock: ClockOffset::default(),
            timeline: None,
            lead: None,
            known: HashMap::new(),
            wakes: Default::default(),
            tints: HashMap::new(),
            models_asked: HashSet::new(),
            map: HashMap::new(),
            sent: f64::NEG_INFINITY,
            unanswered: VecDeque::new(),
            next_request: 0,
            settings: Vec::new(),
            server_spec: None,
            catalogue: None,
            your_car: None,
            cars_told: 0,
            owned: OwnedView::default(),
            refused: None,
            fit: Default::default(),
            trial: None,
            laying: None,
            laid: None,
            next_trial: 0,
            stock: None,
            market: None,
            tunes: Vec::new(),
            retuned: None,
            laptop_refused: None,
            adjusted: Vec::new(),
            adjust_refused: None,
            logging: Default::default(),
            logging_at: 0.0,
            tune_loaded: None,
            log_fetch: None,
            log_fetched: None,
            maps_asked: HashSet::new(),
            baked_for: None,
            dyno: None,
            inputs: VecDeque::new(),
            inputs_sent: None,
            early: VecDeque::new(),
            report: Report::default(),
            password: password.to_string(),
            stream: None,
            origin,
        };
        connection.say(&ToServer::Hello {
            protocol: PROTOCOL,
            map,
            name: name.to_string(),
            password: password.to_string(),
        });
        connection
    }

    /// The driver's latest inputs by step (as sent), the latest last.
    pub(super) fn inputs(&self) -> impl Iterator<Item = (u32, DriverInput)> + '_ {
        self.inputs.iter().copied()
    }

    /// How far getting the server's map is, while joining on another.
    pub fn map_progress(&self) -> Option<super::map_file::Progress> {
        self.stream.as_ref().and_then(|stream| stream.progress())
    }

    /// What streaming the server's map cost so far, on a streamed map.
    pub fn stream_stats(&self) -> Option<super::map_stream::Stats> {
        self.stream.as_ref().map(|stream| stream.stats)
    }

    /// A new tune for our car's ECU from the laptop in it (`ToServer::LaptopTune`): the
    /// server puts it on the car as it drives and says so (`take_retune`).
    pub fn laptop_tune(&mut self, ecu: &crate::physics::engine::ecu::Ecu) {
        self.laptop_refused = None;
        self.say(&ToServer::LaptopTune(Box::new(ecu.clone())));
    }

    /// Asks for knob `knob` of the part at `at` in our car, the seat or a mirror, to be set to `value`
    /// (`ToServer::Adjust`).
    pub fn adjust(&mut self, at: &[u8], knob: u8, value: f32) {
        self.adjust_refused = None;
        self.say(&ToServer::Adjust {
            at: at.to_vec(),
            knob,
            value,
        });
    }

    pub fn say(&mut self, message: &ToServer) {
        self.link.send(message.reliable(), encode(message));
    }

    /// The other players the server puts on our map, where they are by `now` (on
    /// `Time<Real>`): carried on at their speed for a little while.
    pub fn on_map(&self, now: f64) -> impl Iterator<Item = MapPlayer> + '_ {
        self.map.values().map(move |&(player, heard)| {
            let ahead = (now - heard).clamp(0.0, MAP_PREDICT) as f32;
            MapPlayer {
                position: player.position + player.velocity * ahead,
                ..player
            }
        })
    }

    /// Writes `text` in the chat (as one line, cut to `CHAT_LENGTH`); it shows once it's
    /// back from the server.
    pub fn write(&mut self, text: &str) {
        if let Some(text) = clean_chat(text).filter(|_| self.chat_on) {
            self.say(&ToServer::Chat(text));
        }
    }

    /// Whether the event round we're in hides shops' and events' markers (one under way,
    /// in a world of its own: the view's `Rules::private`).
    pub fn in_private_round(&self) -> bool {
        (self.view.as_ref()).is_some_and(|view| view.rules.private)
    }

    /// Asks to go into the event at this place in `events` (stopped on its marker).
    pub fn enter_event(&mut self, event: u16) {
        self.say(&ToServer::EnterEvent(event));
    }

    /// Out of the event we're in (told the server; what we're shown goes at once).
    pub fn leave_event(&mut self) {
        self.forget_view();
        self.say(&ToServer::LeaveEvent);
    }

    /// Does `act` to `row` of the event view's menu `menu` (as we saw it, revision `rev`;
    /// `view::CENTRAL` for the central menu's rows): told the server, an edit shown at once
    /// (`Acks`).
    pub fn menu_act(&mut self, menu: u16, rev: u32, row: u16, act: crate::events::view::Act) {
        let act = self.acks.act(menu, rev, row, act);
        self.say(&ToServer::EventAct(act));
    }

    /// Out of the event view (we left): what we're shown goes now, not once the server
    /// says so.
    pub fn forget_view(&mut self) {
        self.view = None;
        self.acks.clear();
    }

    /// When the server drives (drove) our step `step`, by its clock (s): from the latest
    /// step it told us of (none without word lately).
    pub fn step_time(&self, step: u32) -> Option<f64> {
        let (told, time) = self.timeline?;
        let since = super::steps_after(step, told);
        (since.abs() <= TIMELINE_REACH).then(|| time + f64::from(since) * f64::from(sim::STEP))
    }

    /// The server's time of the latest step of ours it told us of.
    pub fn told_time(&self) -> Option<f64> {
        self.timeline.map(|(_, time)| time)
    }

    /// Our latest step (the one being simulated, in a step), once they run: none until
    /// two inputs are kept (a session's first step, the first after `ToClient::Carless`
    /// cleared them, a game that doesn't simulate its car).
    pub(crate) fn last_step(&self) -> Option<u32> {
        let ran = self.inputs.len() > 1;
        self.inputs.back().filter(|_| ran).map(|&(step, _)| step)
    }

    /// When (the server's clock) a remote car is met and shown as of in our step `step`,
    /// `heard` being the latest the server's word could have come by now: when the server
    /// drives that step of ours, as near as `lead` follows that (see `slew_lead`). Not so
    /// a scripted car (`CarState::scripted`, nothing we do changes where it goes): that's
    /// shown as it went, `SCRIPTED_DELAY` before what's heard. Our own car shown as the
    /// server drives it, and any while our steps don't run ahead of what's heard as they
    /// should (no `last_step` yet), as heard (as long before as the step is).
    fn meet_time(&self, step: u32, heard: f64, car: CarId, latest: &CarState) -> f64 {
        let back = self.last_step().map_or(0.0, |last| {
            f64::from(super::steps_after(last, step)) * f64::from(sim::STEP)
        });
        let heard = heard - back;
        // Watching another: everything as it was a little before (see `following`).
        if let Some(following) = &self.following {
            return heard - following.delay;
        }
        if latest.scripted {
            return heard - SCRIPTED_DELAY;
        }
        match self.lead {
            Some((lead, _)) if Some(car) != self.car => heard + lead,
            _ => heard,
        }
    }

    /// How far past what's heard the server drives our latest step (s): our steps run
    /// ahead of what's heard by the way there and the inputs' margin, within `AHEAD`
    /// (further after a hiccup of the network, till the server takes the spare margin
    /// back: as far as `AHEAD` goes). None (shown as heard) without word on our steps
    /// lately.
    fn timeline_lead(&self, heard: f64) -> Option<f64> {
        let lead = self.step_time(self.last_step()?)? - heard;
        Some(lead.clamp(*AHEAD.start(), *AHEAD.end()))
    }

    /// Moves how far past what's heard remote cars are shown (`lead`, see `meet_time`)
    /// towards how far the server drives our steps (`timeline_lead`), `heard` being the
    /// latest the server's word could have come by now: by at most `SLEW` of the time
    /// since, so the remote cars' time runs a little faster or slower, never stands
    /// still or jumps, while the server moves our steps' offset or catches up with them
    /// (two of our steps driven in one of its ticks: its word on our latest step's time
    /// stands still a while, then jumps). Taken up at once when it's `LEAD_SNAP` off (a
    /// hiccup of the network: the cars jump once) or new.
    fn slew_lead(&mut self, heard: f64) {
        let target = self.timeline_lead(heard);
        self.lead = match (target, self.lead) {
            (Some(target), Some((lead, at))) if (target - lead).abs() <= LEAD_SNAP => {
                let most = SLEW * (heard - at).max(0.0);
                Some((lead + (target - lead).clamp(-most, most), heard))
            }
            (Some(target), _) => Some((target, heard)),
            (None, _) => None,
        };
    }

    /// The time on the server's clock that it is `now` (on `Time<Real>`), as near as the
    /// states that came tell (none before the first).
    pub fn server_time(&self, now: f64) -> Option<f64> {
        self.clock.their(now)
    }

    /// Leaves the server.
    pub fn close(&mut self) {
        self.link.close();
    }
}

/// A car's looks (or a rig's) and name as we were told, and when it was last heard of
/// (s).
#[derive(Default)]
struct Known {
    looks: Option<Looks>,
    rig: Option<Rig>,
    tag: Option<NameTag>,
    heard: f64,
}

/// A car the server sends: another player's or a traffic car (nothing tells which).
#[derive(Component)]
pub struct RemoteCar {
    pub id: CarId,
    /// The latest states, oldest first.
    states: VecDeque<CarState>,
    /// When it was last heard of (our clock, s).
    heard: f64,
    /// Where it is by now, as a body to run into (moving, but never pushed), and as of
    /// when (the server's clock).
    pub body: Option<RigidBody>,
    met: f64,
    /// How far past `met` it was last drawn (s, see `car::Ahead`).
    ahead: f32,
    /// How our car pushed it, which the server's word doesn't show yet.
    kicks: Vec<Kick>,
    drawn: Drawn,
    /// How its latest state (of that time) stands on the ground (see `stance`).
    stance: Option<(f64, Option<[f32; 4]>)>,
}

/// A push our car gave a remote car (as our game worked it out) at `time` on the server's
/// clock: it's taken to move so until a state from then on comes, which shows how it
/// really did (the server's traffic, or the other player's car on the server).
#[derive(Clone, Copy, Debug)]
struct Kick {
    time: f64,
    velocity: Vec3,
    angular_velocity: Vec3,
}

impl RemoteCar {
    /// Its latest state.
    pub fn latest(&self) -> Option<&CarState> {
        self.states.back()
    }

    /// As of when (the server's clock) it was last drawn: the time it's met at in our
    /// latest step, carried on to the frame's time (`car::Ahead`), as what goes with it
    /// (its helicopter, its rocket) is drawn.
    pub fn shown_at(&self) -> f64 {
        self.met + f64::from(self.ahead)
    }

    /// How fast its engine turned (rpm) as it was last drawn (`shown_at`): between the
    /// states around it.
    fn revs(&self) -> Option<f32> {
        let time = self.shown_at();
        let rpm = |state: &CarState| state.motion.engine.rpm;
        match self.states.iter().position(|state| state.time > time) {
            Some(after) if after > 0 => {
                let (a, b) = (&self.states[after - 1], &self.states[after]);
                let share = ((time - a.time) / (b.time - a.time)) as f32;
                Some(rpm(a) + (rpm(b) - rpm(a)) * share)
            }
            Some(_) => self.states.front().map(rpm),
            None => self.states.back().map(rpm),
        }
    }

    /// Its quick travel's rocket at `time` (the server's clock), as `at` has the car: the
    /// clock between the states around it, carried on from the latest (not while it holds).
    pub fn rocket_at(&self, time: f64) -> Option<super::protocol::RocketState> {
        let latest = self.states.back()?;
        let rocket = latest.rocket?;
        let after = self.states.iter().position(|state| state.time > time);
        match after {
            Some(0) => self.states.front()?.rocket.or(Some(rocket)),
            Some(after) => {
                let (a, b) = (&self.states[after - 1], &self.states[after]);
                match (a.rocket, b.rocket) {
                    (Some(ra), Some(rb)) => {
                        let u = ((time - a.time) / (b.time - a.time)) as f32;
                        Some(super::protocol::RocketState {
                            clock: ra.clock + (rb.clock - ra.clock) * u,
                            clouds: ra.clouds + (rb.clouds - ra.clouds) * u,
                            held: ra.held,
                        })
                    }
                    (ra, rb) => ra.or(rb),
                }
            }
            None => {
                let ahead = (time - latest.time).clamp(0.0, SCRIPTED_AHEAD) as f32;
                let clock = if rocket.held {
                    rocket.clock
                } else {
                    (rocket.clock + ahead).min(crate::travel::flight::TRIP)
                };
                Some(super::protocol::RocketState { clock, ..rocket })
            }
        }
    }

    /// Where its rescue helicopter is at `time` (the server's clock), as `at` has the car:
    /// between the poses around it if the car is scripted (each pose's time is its
    /// state's), else carried on from the latest.
    pub fn heli_at(&self, time: f64) -> Option<HeliPose> {
        let latest = self.states.back()?.heli?;
        let poses = self.states.iter().filter_map(|state| state.heli);
        let after = poses.clone().position(|pose| pose.time > time);
        let pose = match after {
            Some(0) => poses.clone().next()?,
            Some(after) if self.states.back()?.scripted => {
                let (a, b) = (poses.clone().nth(after - 1)?, poses.clone().nth(after)?);
                let u = ((time - a.time) / (b.time - a.time)) as f32;
                let h = (b.time - a.time) as f32;
                let (position, velocity) =
                    hermite(a.position, a.velocity, b.position, b.velocity, h, u);
                HeliPose {
                    time,
                    position,
                    velocity,
                    rotation: a.rotation.slerp(b.rotation, u).normalize(),
                    cable: a.cable + (b.cable - a.cable) * u,
                    hooked: a.hooked,
                }
            }
            _ => {
                let limit = if self.states.back()?.scripted {
                    SCRIPTED_AHEAD
                } else {
                    PREDICT
                };
                let ahead = (time - latest.time).clamp(0.0, limit) as f32;
                HeliPose {
                    time,
                    position: latest.position + latest.velocity * ahead,
                    ..latest
                }
            }
        };
        Some(pose)
    }

    /// Where it is (to run into) as of our step `step`, by `connection`'s word, `heard`
    /// being the latest the server's word could have come by now (its clock).
    fn body_at(
        &self,
        connection: &Connection,
        bulk: &Bulk,
        step: u32,
        heard: f64,
    ) -> Option<RigidBody> {
        let time = connection.meet_time(step, heard, self.id, self.states.back()?);
        Some(body_of(&self.at(time).0, bulk))
    }

    /// Where it is at `time` (the server's clock), the state that's from and how long after
    /// it: between its states while there are some after `time` (a scripted car, any while
    /// we watch another player: shown late), else carried on from its latest state, and
    /// pushed as our car pushed it since (`Kick`).
    fn at(&self, time: f64) -> (Kinematics, usize, f32) {
        let last = self.states.len() - 1;
        let (mut at, from, ahead) = match self.states[last] {
            latest if time < latest.time => interpolate(&self.states, time),
            latest if latest.scripted => {
                let time = time.min(latest.time + SCRIPTED_AHEAD);
                let (at, ahead) = predict(&self.states, time);
                (at, last, ahead)
            }
            _ => {
                let (at, ahead) = predict(&self.states, time);
                (at, last, ahead)
            }
        };
        let latest = self.states[last].time;
        for kick in &self.kicks {
            if kick.time > latest && kick.time <= time {
                at.velocity += kick.velocity;
                at.angular_velocity += kick.angular_velocity;
                at.position += kick.velocity * (time - kick.time) as f32;
            }
        }
        (at, from, ahead)
    }
}

/// A body moving as `at`.
fn body_of(at: &Kinematics, bulk: &Bulk) -> RigidBody {
    let mut body = RigidBody::new(at.position, at.rotation, bulk.mass, bulk.inertia);
    body.velocity = at.velocity;
    body.angular_velocity = at.angular_velocity;
    body
}

/// The name a remote car shows over it, in its colour.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Tag(pub NameTag);

fn receive(
    mut commands: Commands,
    mut connection: ResMut<Connection>,
    mut prediction: ResMut<Prediction>,
    (time, arrival): (Res<Time<Real>>, Arrival),
    mut cars: Query<(Entity, &mut RemoteCar, Option<&Looks>, Option<&Tag>)>,
) {
    let now = now(&time);
    let connection = &mut *connection;
    // Cars new to us, with their states, spawned once everything's read (several states
    // of one can come in a frame).
    let mut fresh: Vec<(CarId, VecDeque<CarState>)> = Vec::new();
    // Cars despawned in this call: their entities are still found till the commands
    // run, and an insert on one then panics (a car gone and back in one frame: a state
    // after makes it anew).
    let mut gone: HashSet<Entity> = HashSet::new();
    while let Some(bytes) = connection.link.receive() {
        let Some(message) = decode_with::<ToClient>(&bytes, connection.catalogue.as_ref()) else {
            warn!("The server sent something unreadable");
            continue;
        };
        match message {
            ToClient::Welcome {
                you,
                name,
                car,
                chat,
            } => {
                info!("Joined the server as player {you}, {name}");
                connection.name = name;
                connection.status = Status::Joined { you };
                connection.password.clear();
                connection.car = Some(car);
                connection.chat_on = chat;
            }
            ToClient::Refused(why) => {
                warn!("The server refused: {why}");
                connection.status = Status::Refused(why);
                connection.stream = None;
            }
            ToClient::MapIs { fingerprint, url } => {
                super::map_stream::told(connection, fingerprint, &url);
            }
            ToClient::Joined {
                id,
                name,
                ai: false,
            } => {
                connection.players.insert(id, name);
            }
            ToClient::Joined { id, name, ai: true } => {
                connection.bots.insert(id, name);
            }
            ToClient::Left { id } => {
                if connection.watchers.remove(&id)
                    && let Some(name) = connection.players.get(&id)
                {
                    let said = format!("{name} stopped watching you");
                    connection.watch_notice = Some((said, now));
                }
                connection.players.remove(&id);
                connection.bots.remove(&id);
                connection.pings.remove(&id);
                connection.map.remove(&id);
            }
            ToClient::Looks { car, looks } => {
                for (entity, remote, shown, _) in &cars {
                    if remote.id == car && shown != Some(&*looks) && !gone.contains(&entity) {
                        let bulk = Bulk::of_looks(&looks);
                        commands.entity(entity).try_insert(((*looks).clone(), bulk));
                    }
                }
                let known = connection.known.entry(car).or_default();
                known.looks = Some(*looks);
                known.heard = now;
            }
            ToClient::Rig { car, rig } => {
                // Its body model, if we haven't got it (asked once).
                if crate::body::Model::get(rig.model).is_none()
                    && connection.models_asked.insert(rig.model)
                {
                    connection.say(&ToServer::Model {
                        fingerprint: rig.model,
                    });
                }
                for (entity, remote, ..) in &cars {
                    if remote.id == car && !gone.contains(&entity) {
                        let bulk = Bulk::of_rig(&rig);
                        commands.entity(entity).try_insert(((*rig).clone(), bulk));
                    }
                }
                let known = connection.known.entry(car).or_default();
                known.rig = Some(*rig);
                known.heard = now;
            }
            ToClient::Tag { car, tag } => {
                for (entity, remote, _, shown) in &cars {
                    if remote.id != car
                        || shown.map(|shown| &shown.0) == tag.as_ref()
                        || gone.contains(&entity)
                    {
                        continue;
                    }
                    match &tag {
                        Some(tag) => commands.entity(entity).try_insert(Tag(tag.clone())),
                        None => commands.entity(entity).try_remove::<Tag>(),
                    };
                }
                let known = connection.known.entry(car).or_default();
                known.tag = tag;
                known.heard = now;
            }
            ToClient::Cars { step, cars: states } => {
                // When they came: read now, not the frame's start, which may be long
                // before (see `Arrival`): too early a time would make them look as if
                // they came over quicker than they can, and the clock keeps the quickest
                // for minutes.
                let came = arrival.now();
                for (id, state) in states {
                    // For our wakes, with the box it was last told to have.
                    let hull = (connection.known.get(&id)).and_then(|known| {
                        let looks = known.looks.as_ref().map(|looks| looks.hull);
                        looks.or(known.rig.as_ref().map(|rig| rig.hull))
                    });
                    connection.wakes.keep(step, id, &state, hull);
                    connection.clock.heard(state.time, came);
                    let report = &mut connection.report;
                    report.states += 1;
                    let late = connection.clock.ours(state.time).map_or(0.0, |t| came - t);
                    report.late = report.late.max(late);
                    report.late_count += usize::from(late > LATE);
                    if let Some(following) = (connection.following.as_mut()).filter(|f| f.car == id)
                    {
                        following.heard(now, late);
                    }
                    if let Some(known) = connection.known.get_mut(&id) {
                        known.heard = now;
                    }
                    let found = (cars.iter_mut())
                        .find(|(entity, car, ..)| car.id == id && !gone.contains(entity));
                    if let Some((_, mut car, ..)) = found {
                        car.heard = now;
                        if car.states.back().is_none_or(|last| state.time > last.time) {
                            // Only cars sent often (near): far ones go further between
                            // states, but nobody sees them jump.
                            let last = car.states.back().unwrap().time;
                            if state.time - last <= 0.11 {
                                let (predicted, _) = predict(&car.states, state.time);
                                let jump = predicted.position.distance(state.position);
                                if jump > report.jump.0 {
                                    report.jump = (jump, id);
                                }
                            }
                            car.states.push_back(state);
                            if car.states.len() > KEPT {
                                car.states.pop_front();
                            }
                        }
                        continue;
                    }
                    // A car new to us (or back in range).
                    match fresh.iter_mut().find(|(fresh, _)| *fresh == id) {
                        Some((_, states)) => {
                            if states.back().is_none_or(|last| state.time > last.time) {
                                states.push_back(state);
                            }
                        }
                        None => fresh.push((id, VecDeque::from([state]))),
                    }
                }
                connection.wakes.forget(step);
            }
            ToClient::Tint { car, tint } => match tint {
                Some(tint) => {
                    connection.tints.insert(car, tint);
                }
                None => {
                    connection.tints.remove(&car);
                }
            },
            ToClient::Gone { car } => {
                fresh.retain(|(id, _)| *id != car);
                // (Told afresh when it's back; our own car's is told wherever it is.)
                if connection.car != Some(car) {
                    connection.tints.remove(&car);
                }
                for (entity, remote, ..) in &cars {
                    if remote.id == car && gone.insert(entity) {
                        commands.entity(entity).despawn();
                    }
                }
                // A state still on its way mustn't bring it back with its looks.
                connection.known.remove(&car);
            }
            ToClient::Map(players) => {
                for player in players {
                    connection.map.insert(player.id, (player, now));
                }
            }
            ToClient::Catalogue(catalogue) => {
                // The body models we haven't got.
                for chassis in &catalogue.chassis {
                    let model = chassis.body.model;
                    if model != 0 && crate::body::Model::get(model).is_none() {
                        connection.say(&ToServer::Model { fingerprint: model });
                    }
                }
                commands.insert_resource(Current(catalogue.clone()));
                connection.catalogue = Some(catalogue);
            }
            ToClient::Carless { garage, said } => {
                // Our car is gone (`take_your_car` drops it): into the garage park's hall.
                connection.carless = Some(garage);
                connection.carless_said = Some(said);
                connection.your_car = None;
                connection.server_spec = None;
                connection.settings.clear();
                connection.inputs.clear();
                connection.inputs_sent = None;
            }
            ToClient::YourCar(spec) => {
                connection.carless = None;
                connection.cars_told = connection.cars_told.wrapping_add(1);
                // Built as told once our requests are answered (a setting a shop shows
                // on our car that the server hasn't answered yet stays till then).
                if connection.waiting() {
                    connection.server_spec = Some(*spec);
                } else {
                    connection.server_spec = Some((*spec).clone());
                    connection.your_car = Some(*spec);
                }
            }
            ToClient::Done { id } => {
                connection
                    .unanswered
                    .retain(|&request| (request.wrapping_sub(id) as i32) > 0);
                if connection.unanswered.is_empty() {
                    connection.ask_settings();
                }
                if !connection.waiting()
                    && let Some(spec) = connection.server_spec.clone()
                {
                    // The one place a shop's preview on our car ends: it's the server's
                    // car now, whether it took what was asked or not (nothing to do if
                    // it's what we have: `take_your_car`).
                    connection.your_car = Some(spec);
                }
            }
            ToClient::Owned { owned, why } => {
                connection.owned = *owned;
                // (What was brought may be another part now.)
                connection.trial = None;
                connection.refused = why.map(|why| (why, now));
            }
            ToClient::Fit(fit) => connection.fit = *fit,
            ToClient::Tried { id, why, hits } => {
                if let Some(trial) = &mut connection.trial
                    && trial.id == id
                {
                    trial.answer = Some((why, hits));
                }
            }
            ToClient::Laid { id, plan, why } => {
                if connection.laying == Some(id) {
                    connection.laying = None;
                    connection.laid = Some(plan.ok_or(why));
                }
            }
            ToClient::Stock(stock) => connection.stock = Some(*stock),
            ToClient::Market(market) => connection.market = Some(*market),
            ToClient::Tunes(tunes) => connection.tunes = tunes,
            ToClient::Retuned { ecu, why } => {
                if let Some(spec) = &mut connection.server_spec {
                    spec.ecu = (*ecu).clone();
                }
                connection.retuned = Some(*ecu);
                connection.laptop_refused = why.map(|why| (why, now));
            }
            ToClient::Adjusted {
                at,
                knob,
                value,
                why,
            } => match why {
                Some(why) => connection.adjust_refused = Some((why, now)),
                None => {
                    if let Some(spec) = &mut connection.server_spec {
                        crate::fitting::set_knob_at(&mut spec.car, &at, knob, value);
                    }
                    connection.adjusted.push((at, knob, value));
                }
            },
            ToClient::LogPiece {
                id,
                index,
                size,
                bytes,
            } => crate::logs::fetch::piece(connection, id, index, size, bytes.0),
            ToClient::Logging(status) => {
                connection.logging = status;
                connection.logging_at = now;
            }
            ToClient::Maps { fingerprint, text } => {
                let text = text.and_then(|text| crate::physics::engine::store::unpack(&text.0));
                // Cached, if they're what was asked for. (The server gives only cars whose
                // maps it has.)
                match text.filter(|text| EngineMaps::from_text(text, fingerprint).is_some()) {
                    Some(text) => crate::workshop::keep_text(fingerprint, &text),
                    None => {
                        warn!("The server hasn't got the maps of our engine ({fingerprint:016x})")
                    }
                }
            }
            ToClient::BakedFor {
                fingerprint,
                text,
                why,
            } => {
                let text = text.and_then(|text| crate::physics::engine::store::unpack(&text.0));
                let maps = match text {
                    Some(text) => match EngineMaps::from_text(&text, fingerprint) {
                        Some(maps) => {
                            crate::workshop::keep_text(fingerprint, &text);
                            Ok(maps)
                        }
                        None => Err("The server's maps don't fit the engine.".to_string()),
                    },
                    None => Err(why),
                };
                connection.baked_for = Some((fingerprint, maps));
            }
            ToClient::Dyno(said) => connection.dyno = Some(said),
            ToClient::Following { player, car, why } => {
                let was = connection.following.as_ref().map(|f| (f.player, f.car));
                connection.following = match player {
                    Some(player) if was == Some((player, car)) => connection.following.take(),
                    Some(player) => Some(super::following::Following::new(player, car)),
                    None => None,
                };
                if !why.is_empty() {
                    connection.watch_notice = Some((why, now));
                }
            }
            ToClient::Watched { by, on } => {
                let name = connection.players.get(&by).cloned().unwrap_or_default();
                let said = if on {
                    connection.watchers.insert(by);
                    format!("{name} is watching you")
                } else {
                    connection.watchers.remove(&by);
                    format!("{name} stopped watching you")
                };
                connection.watch_notice = Some((said, now));
            }
            ToClient::Model { fingerprint, text } => {
                let text = text.and_then(|text| crate::physics::engine::store::unpack(&text.0));
                let kept = text.ok_or_else(|| "the server hasn't got it".to_string());
                if let Err(e) = kept.and_then(|text| crate::body::Model::keep(fingerprint, &text)) {
                    warn!("Body model {fingerprint:016x}: {e}");
                }
            }
            ToClient::Shops(shops) => connection.shops = shops,
            ToClient::Events(events) => connection.events = events,
            ToClient::Travel { points, rocket } => {
                connection.travel = points;
                if rocket != 0 && crate::body::Model::get(rocket).is_none() {
                    connection.say(&ToServer::Model {
                        fingerprint: rocket,
                    });
                }
                connection.rocket = rocket;
            }
            ToClient::TravelRefused(why) => {
                connection.refused = Some((why, now));
                // (Refused as the rocket has the car already: that trip goes on.)
                if connection.trip_from.is_none() {
                    connection.trip = None;
                }
            }
            ToClient::EventView(view) => {
                let connection = &mut *connection;
                (connection.acks).take(&mut connection.view, view.map(|view| *view));
            }
            ToClient::Busy(busy) => connection.busy = busy.into_iter().collect(),
            ToClient::Heli(pose) => connection.hunt_heli = Some((pose, now)),
            ToClient::Pace { early } => {
                connection.early.push_back((early, now));
                while connection
                    .early
                    .front()
                    .is_some_and(|&(_, said)| now - said > PACE_MEMORY)
                {
                    connection.early.pop_front();
                }
            }
            ToClient::Yours(yours) => {
                let newer = (connection.timeline)
                    .is_none_or(|(step, _)| super::steps_after(yours.step, step) >= 0);
                if newer {
                    connection.timeline = Some((yours.step, yours.time));
                }
                prediction.heard(yours);
            }
            ToClient::Pings(pings) => {
                connection.pings = pings.into_iter().collect();
            }
            ToClient::Clock(reading) => {
                connection.daytime = Some(super::daytime::GameClock::showing(reading, now));
                connection.server_clock = Some(super::daytime::GameClock::read_off(reading));
            }
            ToClient::Weather(told) => {
                connection.weather = Some(crate::weather::Known::told(told, now));
            }
            ToClient::Train(looks) => {
                let model = looks.model;
                if connection.train != Some(looks)
                    && model != 0
                    && crate::body::Model::get(model).is_none()
                {
                    connection.say(&ToServer::Model { fingerprint: model });
                }
                connection.train = Some(looks);
            }
            ToClient::Chat { from, text } => {
                let from = match (from, &connection.status) {
                    (SERVER, _) => None,
                    (id, Status::Joined { you }) if id == *you => Some(connection.name.clone()),
                    (id, _) => Some(connection.players.get(&id).cloned().unwrap_or_default()),
                };
                connection.chat.push_back(ChatLine {
                    from,
                    text,
                    at: now,
                });
                if connection.chat.len() > CHAT_KEPT {
                    connection.chat.pop_front();
                }
            }
        }
    }
    let report = &mut connection.report;
    if now - report.since >= REPORT {
        if report.states > 0 {
            info!(
                "Last {REPORT} s: {} car states, of a car near the farthest {:.2} m from its \
                 prediction (car {}); {} came over \
                 {:.0} ms later than the quickest, the latest {:.0} ms",
                report.states,
                report.jump.0,
                report.jump.1,
                report.late_count,
                LATE * 1000.0,
                report.late * 1000.0
            );
        }
        *report = Report {
            since: now,
            ..Report::default()
        };
    }
    (connection.map).retain(|_, &mut (_, heard)| now - heard < MAP_GONE);
    (connection.known).retain(|_, known| now - known.heard < FORGET);
    let ended = matches!(connection.status, Status::Lost(_) | Status::Refused(_));
    if !connection.link.is_open() && !ended {
        let why = (connection.link.problem())
            .unwrap_or_else(|| "The connection to the server was lost".to_string());
        warn!("{why}");
        connection.status = Status::Lost(why);
        connection.view = None;
        for (entity, ..) in &cars {
            if gone.insert(entity) {
                commands.entity(entity).despawn();
            }
        }
    }
    let joined = matches!(connection.status, Status::Joined { .. });
    for (id, states) in fresh.into_iter().filter(|_| joined) {
        let state = *states.back().expect("a state");
        let mut entity = commands.spawn((
            RemoteCar {
                id,
                states,
                heard: now,
                body: None,
                met: 0.0,
                ahead: 0.0,
                kicks: Vec::new(),
                drawn: Drawn::default(),
                stance: None,
            },
            Transform::from_translation(state.position).with_rotation(state.rotation),
            state.motion,
            Moving::default(),
        ));
        if let Some(known) = connection.known.get(&id) {
            if let Some(looks) = &known.looks {
                entity.insert((looks.clone(), Bulk::of_looks(looks)));
            }
            if let Some(rig) = &known.rig {
                entity.insert((rig.clone(), Bulk::of_rig(rig)));
            }
            if let Some(tag) = &known.tag {
                entity.insert(Tag(tag.clone()));
            }
        }
    }
}

/// Runs our simulation's clock a little faster when our inputs come to the server late,
/// slower when they come too early, so they come just in time (the server drives our car
/// on its own clock). Each step simulates `sim::STEP` all the same: only how many there
/// are a second changes, by a few percent at most. A slow frame catches up at
/// most `MOST_FRAME`.
fn pace(
    connection: Res<Connection>,
    time: Res<Time<Real>>,
    mut fixed: ResMut<Time<Fixed>>,
    mut virtual_time: ResMut<Time<Virtual>>,
) {
    let most = std::time::Duration::from_secs_f64(MOST_FRAME);
    if virtual_time.max_delta() != most {
        virtual_time.set_max_delta(most);
    }
    let now = now(&time);
    let heard = connection
        .early
        .back()
        .is_some_and(|&(_, at)| now - at < PACE_GONE);
    let least = (connection.early.iter()).map(|&(early, _)| early).min();
    let pace = match least {
        Some(early) if heard => {
            (PACE_GAIN * f64::from(f32::from(early) - EARLY)).clamp(-MOST_PACE, MOST_PACE)
        }
        _ => 0.0,
    };
    let step = std::time::Duration::from_secs_f64((1.0 + pace) / crate::sim::CHASSIS_HZ);
    if fixed.timestep() != step {
        fixed.set_timestep(step);
    }
}

/// Gives a remote car its looks (or rig) and name once they're here: a state can
/// overtake them (it comes as a datagram, they come over the stream) and spawn the car
/// first.
#[allow(clippy::type_complexity)]
fn dress_cars(
    mut commands: Commands,
    connection: Res<Connection>,
    cars: Query<(Entity, &RemoteCar, Has<Looks>, Has<Rig>, Has<Tag>)>,
) {
    for (entity, car, has_looks, has_rig, has_tag) in &cars {
        let Some(known) = connection.known.get(&car.id) else {
            continue;
        };
        if !has_looks && let Some(looks) = &known.looks {
            commands
                .entity(entity)
                .insert((looks.clone(), Bulk::of_looks(looks)));
        }
        if !has_rig && let Some(rig) = &known.rig {
            commands
                .entity(entity)
                .insert((rig.clone(), Bulk::of_rig(rig)));
        }
        if !has_tag && let Some(tag) = &known.tag {
            commands.entity(entity).insert(Tag(tag.clone()));
        }
    }
}

/// Every car shows the tint the server says it has (`Connection::tints`): the others'
/// by their number, our own by ours.
#[allow(clippy::type_complexity)]
fn tint_cars(
    mut commands: Commands,
    connection: Res<Connection>,
    cars: Query<(Entity, Option<&RemoteCar>, Option<&Tint>), Or<(With<RemoteCar>, With<Car>)>>,
) {
    for (entity, remote, shown) in &cars {
        let id = remote.map(|remote| remote.id).or(connection.car);
        let tint = id.and_then(|id| connection.tints.get(&id)).copied();
        match (tint, shown) {
            (Some(tint), Some(shown)) if shown.0 == tint => {}
            (Some(tint), _) => {
                commands.entity(entity).try_insert(Tint(tint));
            }
            (None, Some(_)) => {
                commands.entity(entity).try_remove::<Tint>();
            }
            (None, None) => {}
        }
    }
}

/// Keeps the driver's input in each simulation step, to send.
fn record_input(mut connection: ResMut<Connection>, input: Res<StepInput>) {
    let inputs = &mut connection.inputs;
    inputs.push_back((input.step, input.input));
    while inputs.len() > MOST_INPUTS {
        inputs.pop_front();
    }
}

/// The driver's input in every step (the server drives our car from them), and that
/// we're still here.
fn send(mut connection: ResMut<Connection>, time: Res<Time<Real>>) {
    let now = now(&time);
    // Still here (the inputs say so too, unless we have no car). Also while getting the
    // server's map: reading it can take longer than the server waits for a silent player.
    let joined = matches!(connection.status, Status::Joined { .. });
    let fetching = (connection.stream.as_ref()).is_some_and(super::map_stream::Stream::joining);
    if (joined || fetching) && now - connection.sent >= 1.0 {
        connection.sent = now;
        connection.say(&ToServer::Here);
    }
    if !joined || connection.carless.is_some() {
        return;
    }
    if let Some(&(last, _)) = connection.inputs.back()
        && connection.inputs_sent != Some(last)
    {
        let new = connection
            .inputs_sent
            .map_or(u32::MAX, |sent| last.wrapping_sub(sent));
        let count = (new.saturating_add(INPUTS_AGAIN) as usize).min(connection.inputs.len());
        let inputs = connection.inputs.iter().rev().take(count).rev();
        let inputs = inputs.map(|&(_, input)| input).collect();
        connection.inputs_sent = Some(last);
        connection.say(&ToServer::Inputs { last, inputs });
    }
}

/// On a quick travel (`Connection::trip`) once the server's rocket has our car: keeps where
/// it started (`Connection::trip_from`, for the map's focus) and tells the server, once,
/// when the map round the point is here (`ToServer::TripReady`: it lands only then).
fn follow_trip(
    mut connection: ResMut<Connection>,
    (terrain, rings): (Res<Terrain>, Option<Res<super::map_stream::Rings>>),
    remote: Query<&RemoteCar>,
) {
    let Some(to) = connection.trip else {
        return;
    };
    let ours = (remote.iter()).find(|car| Some(car.id) == connection.car);
    let Some(state) = ours.and_then(RemoteCar::latest) else {
        return;
    };
    if state.rocket.is_none() {
        return;
    }
    if connection.trip_from.is_none() {
        connection.trip_from = Some(state.position.xz());
    }
    let hold = rings.map_or(super::map_stream::HOLD, |rings| rings.hold);
    if !connection.trip_ready && terrain.settled(to, hold) {
        connection.trip_ready = true;
        connection.say(&ToServer::TripReady);
    }
}

/// While the server has our car (`Spectating`): it isn't driven or simulated here
/// (`ServerDriven`), and it's hidden, following our car as the server sends it to everyone,
/// which is drawn (and heard, helicopter and all) like any other car instead. Carried, its
/// gauges are the server's too: `predict::reconcile` loads its states ten times a second,
/// and its revs and its wheels' speed follow the copy every frame here. Given back, ours is
/// shown again and the server's copy hidden until it's gone.
#[allow(clippy::type_complexity)]
fn spectate(
    mut commands: Commands,
    (connection, prediction): (Res<Connection>, Res<Prediction>),
    spectating: Option<Res<Spectating>>,
    mut cars: Query<(
        Entity,
        &mut Car,
        &mut Transform,
        Has<ServerDriven>,
        Option<&Visibility>,
    )>,
    remote: Query<(Entity, &RemoteCar, &Transform, &Moving, Option<&Visibility>), Without<Car>>,
) {
    let on = spectating.as_ref().is_some_and(|s| s.0.is_some());
    let carried = spectating.is_some_and(|s| s.notice().is_some());
    // Held on a streamed map where the ground isn't here (`predict::reconcile`): not
    // driven or simulated here either, but shown as ours, the server's states loaded.
    let held = !on && prediction.holding();
    let mut seen = None;
    for (entity, car, transform, moving, visibility) in &remote {
        if Some(car.id) != connection.car {
            continue;
        }
        let wanted = if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if visibility != Some(&wanted) {
            commands.entity(entity).insert(wanted);
        }
        let velocity = car.latest().map_or(Vec3::ZERO, |state| state.velocity);
        seen = Some((*transform, velocity, car.revs(), moving.rolling));
    }
    if let Ok((entity, mut car, mut transform, driven, visibility)) = cars.single_mut() {
        if (on || held) && !driven {
            commands.entity(entity).insert(ServerDriven);
        } else if !on && !held && driven {
            commands.entity(entity).remove::<ServerDriven>();
        }
        let wanted = if on {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if visibility.is_some_and(|v| *v != wanted) || (visibility.is_none() && on) {
            commands.entity(entity).insert(wanted);
        }
        if on && let Some((at, velocity, revs, rolling)) = seen {
            car.body.position = at.translation;
            car.body.rotation = at.rotation;
            car.body.velocity = velocity;
            car.body.angular_velocity = Vec3::ZERO;
            *transform = at;
            if carried {
                car.drivetrain.rpm = revs.unwrap_or(car.drivetrain.rpm);
                for (corner, rate) in car.corners.iter_mut().zip(rolling) {
                    corner.omega = rate;
                }
            }
        }
    }
}

/// What `move_cars` reads and moves of a remote car.
type RemoteParts = (
    Entity,
    &'static mut RemoteCar,
    &'static mut Transform,
    &'static mut Motion,
    &'static mut Moving,
    Option<&'static Looks>,
    Option<&'static Bulk>,
    Has<Ghost>,
    Has<Tag>,
    Option<&'static Children>,
);

/// Once a frame, after what came is read: the time remote cars are shown as of follows
/// the server's timeline of our steps (`Connection::slew_lead`), for the rest of the frame
/// and the next frame's steps (`place_bodies`, `reconcile`'s replays and `move_cars` alike).
fn follow_timeline(
    (time, fixed): (Res<Time<Real>>, Res<Time<Fixed>>),
    mut connection: ResMut<Connection>,
) {
    if let Some(heard) = connection.clock.their(super::stamp(&time, &fixed)) {
        connection.slew_lead(heard);
    }
}

/// Shows each remote car where it's predicted to be by the end of the last simulation
/// step (as the server has it when it drives that step of ours: `Connection::meet_time`),
/// and keeps its body there, then draws it carried on from there to the frame's time at
/// the velocity and turn it's carried on with (`car::Ahead`), as our own car is drawn
/// (and the camera placed): drawn at another time than ours, a car keeping pace with ours
/// would shake by its speed times the step's overstep, which changes from frame to frame.
/// Only the drawing is carried on: its `body` (what our car runs into) and the time it's
/// met at stay the step's.
fn move_cars(
    (time, fixed, ahead): (Res<Time<Real>>, Res<Time<Fixed>>, Res<crate::car::Ahead>),
    mut connection: ResMut<Connection>,
    (ghost_players, terrain): (Res<GhostPlayers>, Res<Terrain>),
    mut drawn_at: Local<Option<f64>>,
    mut commands: Commands,
    (mut cars, own): (Query<RemoteParts>, Query<&Car>),
    sighted: crate::visuals::Sighted,
) {
    if let Some(following) = &mut connection.following {
        following.settle(now(&time));
    }
    // (Watching another, the camera is far from our car: every car seated.)
    let own = (own.single().ok())
        .map(|car| car.body.position)
        .filter(|_| connection.following.is_none());
    let at = super::stamp(&time, &fixed);
    let Some(their) = connection.clock.their(at) else {
        return;
    };
    let dt = drawn_at.map_or(0.0, |before| (at - before).max(0.0) as f32);
    *drawn_at = Some(at);
    let step = connection.last_step();
    let past_step = ahead.time();
    for (
        entity,
        mut car,
        mut transform,
        mut motion,
        mut moving,
        looks,
        bulk,
        ghost,
        tagged,
        children,
    ) in &mut cars
    {
        let car = &mut *car;
        let latest = car.states.back().unwrap();
        let time = step.map_or(their, |step| {
            connection.meet_time(step, their, car.id, latest)
        });
        // (A state from a push on shows how it went.)
        let latest = latest.time;
        car.kicks.retain(|kick| kick.time > latest);
        let (by_now, from, ahead) = car.at(time);
        let pose = car.drawn.follow(&by_now, dt);
        // In a race without contact, a car with a name (in a round, a player's) is one.
        let ghostly = car.states.back().unwrap().ghost || (ghost_players.0 && tagged);
        if ghostly && !ghost {
            commands.entity(entity).insert(Ghost);
        } else if !ghostly && ghost {
            commands.entity(entity).remove::<Ghost>();
        }
        // As the state it's from, the wheels rolling on as fast as they did from it to the
        // next (from the one before to the latest).
        *motion = car.states[from].motion;
        // (From its first state alone: rolling as fast as it goes.)
        let forward = by_now.velocity.dot(by_now.rotation * Vec3::NEG_Z);
        let mut rolling: [f32; 4] = looks.map_or([0.0; 4], |looks| {
            std::array::from_fn(|corner| forward / looks.axles[corner / 2].radius)
        });
        if let Some(last) = car.states.len().checked_sub(2) {
            let first = from.min(last);
            let (before, after) = (&car.states[first], &car.states[first + 1]);
            if after.time > before.time {
                let between = (after.time - before.time) as f32;
                let wheels = after.motion.wheels.iter().zip(&before.motion.wheels);
                for ((wheel, rate), (to, was)) in
                    motion.wheels.iter_mut().zip(&mut rolling).zip(wheels)
                {
                    *rate = WheelMotion::turned(was.spin, to.spin) / between;
                    wheel.spin += *rate * ahead;
                }
            }
        }
        // How it moves as carried on (not the glide to it: see `Moving`).
        *moving = Moving {
            velocity: by_now.velocity,
            turning: by_now.turning,
            rolling,
        };
        // Standing on its wheels (a scripted car hangs from its helicopter), near enough
        // to see them: on the ground as its latest state stood on it. Seated only where a
        // view saw it last frame (see `Drawn::stand`).
        let state = &car.states[from];
        let near = own.is_none_or(|own| own.distance(pose.0) < SEAT_RANGE);
        let stance = looks.filter(|_| near && !state.scripted).and_then(|looks| {
            let stance = match car.stance {
                Some((time, stance)) if time == state.time => stance,
                _ => stance(&terrain, looks, state),
            };
            car.stance = Some((state.time, stance));
            Some((looks, stance?))
        });
        let seen = sighted.saw(children);
        let pose = (car.drawn).stand(&terrain, pose, &mut motion.wheels, stance, seen, dt);
        let pose = crate::car::carried_on(pose, by_now.velocity, by_now.turning, past_step);
        (transform.translation, transform.rotation) = pose;
        for (wheel, rate) in motion.wheels.iter_mut().zip(rolling) {
            wheel.spin += rate * past_step;
        }
        car.body = bulk.map(|bulk| body_of(&by_now, bulk));
        (car.met, car.ahead) = (time, past_step);
    }
}

/// In each simulation step, before our car meets them: the remote cars' bodies where they
/// are as of the step (`move_cars` only places them once a frame, after the steps).
fn place_bodies(
    time: Res<Time<Real>>,
    fixed: Res<Time<Fixed>>,
    connection: Res<Connection>,
    mut cars: Query<(&mut RemoteCar, &Bulk)>,
) {
    let (Some(step), Some(heard)) = (
        connection.last_step(),
        connection.clock.their(super::stamp(&time, &fixed)),
    ) else {
        return;
    };
    for (mut car, bulk) in &mut cars {
        car.body = car.body_at(&connection, bulk, step, heard);
        if let Some(latest) = car.states.back() {
            car.met = connection.meet_time(step, heard, car.id, latest);
        }
    }
}

/// In each simulation step, before our car's: the cars whose wakes it may meet
/// (`sim::Wakes`), from the states the server sent a little before (`wakes_at`). None while
/// our car is a ghost or nobody's at the wheel, as on the server.
fn find_wakes(
    (connection, step): (Res<Connection>, Res<StepInput>),
    mut wakes: ResMut<crate::sim::Wakes>,
    ours: Query<Has<Ghost>, (With<Car>, Without<ServerDriven>)>,
) {
    wakes.0.clear();
    let (Some(last), Ok(false)) = (connection.last_step(), ours.single()) else {
        return;
    };
    if step.input.away {
        return;
    }
    wakes_at(&connection, last, &mut wakes.0);
}

/// The cars whose wakes our car meets in our step `step`, as the server has them for it
/// (see `drafting`): the states it sent us `drafting::DELAY` steps before, as they came.
/// Into `out`, in place of what was in it.
pub(super) fn wakes_at(connection: &Connection, step: u32, out: &mut Vec<(RigidBody, Obb)>) {
    connection.wakes.at_into(step, connection.car, out);
}

/// How a car moves at some moment.
#[derive(Clone, Copy, Debug)]
struct Kinematics {
    position: Vec3,
    rotation: Quat,
    velocity: Vec3,
    angular_velocity: Vec3,
    /// How it's taken to go on turning (see `turning`).
    turning: Vec3,
}

/// How a car turning at `angular_velocity` is taken to go on turning: about its own
/// upright axis as it does, and pitching and rolling only if it tumbles. A body pitching
/// or rolling slower than `SPRINGS` is moving on its springs (squatting, diving, leaning
/// into a bend), which ends within a fraction of a second where the car's stance settles:
/// carried on, a car braking would dive on through the road and, its velocity turning
/// with it, drive down into it (and hop into the air when it pulls away).
fn turning(rotation: Quat, angular_velocity: Vec3) -> Vec3 {
    let up = rotation * Vec3::Y;
    let yaw = up * angular_velocity.dot(up);
    let tilt = angular_velocity - yaw;
    let rate = tilt.length();
    let tumbling = ((rate - SPRINGS) / (TUMBLING - SPRINGS)).clamp(0.0, 1.0);
    yaw + tilt * tumbling
}

impl Kinematics {
    /// Carried on `dt` seconds: turning as it's taken to (`turning`), its velocity turning
    /// with it and changing by `acceleration` (in the car's frame) until it stops.
    fn ahead(mut self, mut acceleration: Vec3, dt: f32) -> Self {
        let mut local = self.rotation.inverse() * self.velocity;
        let steps = (dt / sim::STEP).ceil().max(1.0);
        let h = dt / steps;
        // (A step's turn, worked out again only where the turning changes.)
        let mut turn = Quat::from_scaled_axis(self.turning * h);
        for _ in 0..steps as usize {
            let next = local + acceleration * h;
            if next.dot(local) < 0.0 {
                // Braked to a stop (not into reversing).
                local = Vec3::ZERO;
                acceleration = Vec3::ZERO;
                self.angular_velocity = Vec3::ZERO;
                self.turning = Vec3::ZERO;
                turn = Quat::from_scaled_axis(self.turning * h);
            } else {
                local = next;
            }
            self.rotation = (turn * self.rotation).normalize();
            self.position += self.rotation * local * h;
        }
        self.velocity = self.rotation * local;
        self
    }
}

impl CarState {
    fn kinematics(&self) -> Kinematics {
        Kinematics {
            position: self.position,
            rotation: self.rotation,
            velocity: self.velocity,
            angular_velocity: self.angular_velocity,
            turning: turning(self.rotation, self.angular_velocity),
        }
    }
}

/// The acceleration from `before` to `after`, in the car's frame (so a steady turn has
/// none: the velocity turns with the car), along and across it only (not the bumps).
fn acceleration(before: &CarState, after: &CarState) -> Vec3 {
    let between = after.time - before.time;
    if !(0.001..=1.0).contains(&between) {
        return Vec3::ZERO;
    }
    let local = |k: Kinematics| k.rotation.inverse() * k.velocity;
    let change = (local(after.kinematics()) - local(before.kinematics())) / between as f32;
    Vec3::new(change.x, 0.0, change.z).clamp_length_max(MOST_ACCELERATION)
}

/// How fast a car turned about its upright axis from `before` to `after` (rad/s, about
/// `after`'s upright axis), if they're `TURN_WINDOW` apart at most: the turn as each was
/// sent, unwound by the turning rates they were sent with (a car spinning more than half
/// a turn between them).
fn yaw_between(before: &CarState, after: &CarState) -> Option<f32> {
    let between = (after.time - before.time) as f32;
    if !(0.001..=TURN_WINDOW).contains(&between) {
        return None;
    }
    let up = after.rotation * Vec3::Y;
    let mut turn = after.rotation * before.rotation.inverse();
    if turn.w < 0.0 {
        turn = -turn;
    }
    // (The turn's twist about the upright axis.)
    let mut angle = 2.0 * maths::atan2(turn.xyz().dot(up), turn.w);
    let sent = (before.angular_velocity.dot(before.rotation * Vec3::Y)
        + after.angular_velocity.dot(up))
        / 2.0
        * between;
    angle += std::f32::consts::TAU * ((sent - angle) / std::f32::consts::TAU).round();
    Some(angle / between)
}

/// Where a car is at `time` (its clock): its latest state carried on up to `PREDICT`, and
/// how long after that state. How it goes on is how it went over its last few states
/// (since the earliest within `TURN_SPAN`, else the one before if within `TURN_WINDOW`;
/// never across a move, `went_on`; its latest's own alone after a gap or from its
/// first): turning about its upright axis as it turned (`yaw_between`), moving sideways
/// as it moved (`sideways_between`) and speeding up or slowing down as it did. Traffic
/// is sent turning at one simulation step's turn, a pulse at each corner of its lane's
/// line (`traffic::driver`), its centre swinging sideways with it: carried on with
/// those, it swung from side to side from state to state, the more the further it's
/// carried on.
fn predict(states: &VecDeque<CarState>, time: f64) -> (Kinematics, f32) {
    let latest = states.back().unwrap();
    // (Back over states that went on from each other: not across a move.)
    let mut went_on = (states.iter().rev().zip(states.iter().rev().skip(1)))
        .take_while(|(after, before)| went_on(before, after))
        .map(|(_, before)| before);
    let before = went_on.next();
    let since = (before.into_iter().chain(went_on))
        .take_while(|state| latest.time - state.time <= TURN_SPAN)
        .last()
        .or(before);
    let mut at = latest.kinematics();
    let mut acceleration = Vec3::ZERO;
    if let Some(since) = since {
        acceleration = self::acceleration(since, latest);
        if let Some(yaw) = yaw_between(since, latest) {
            let up = latest.rotation * Vec3::Y;
            let change = up * (yaw - latest.angular_velocity.dot(up));
            at.angular_velocity += change;
            at.turning += change;
            let right = latest.rotation * Vec3::X;
            let sideways = sideways_between(since, latest, yaw);
            at.velocity += right * (sideways - at.velocity.dot(right));
        }
    }
    let ahead = (time - latest.time).clamp(0.0, PREDICT) as f32;
    (at.ahead(acceleration, ahead), ahead)
}

/// Whether a car went on from `before` to `after` as it moved (the way between them
/// within `MOST_JUMP` of their velocities' mean over the time): not moved by the server
/// (put somewhere, staged, rescued) in between.
fn went_on(before: &CarState, after: &CarState) -> bool {
    let between = (after.time - before.time) as f32;
    let way = (before.velocity + after.velocity) / 2.0 * between;
    (after.position - before.position).distance(way) <= MOST_JUMP
}

/// How fast a car moved sideways from `before` to `after` (m/s, to its right), turning
/// at `yaw` (rad/s) about `after`'s upright axis meanwhile: the way between them across
/// how it pointed halfway.
fn sideways_between(before: &CarState, after: &CarState, yaw: f32) -> f32 {
    let between = (after.time - before.time) as f32;
    let up = after.rotation * Vec3::Y;
    let halfway = Quat::from_axis_angle(up, -yaw * between / 2.0) * after.rotation;
    (after.position - before.position).dot(halfway * Vec3::X) / between
}

/// Where a car was at `time` (its clock), before its latest state: on a cubic through the
/// positions and velocities of its states around it (as the first, before that), the
/// state before it and how long after that.
fn interpolate(states: &VecDeque<CarState>, time: f64) -> (Kinematics, usize, f32) {
    match states.iter().position(|state| state.time > time) {
        Some(after) if after > 0 => {
            let (a, b) = (&states[after - 1], &states[after]);
            let h = (b.time - a.time) as f32;
            let since = (time - a.time) as f32;
            let u = since / h;
            let (position, velocity) =
                hermite(a.position, a.velocity, b.position, b.velocity, h, u);
            // (Between its states it turns as it did, whatever way.)
            let angular_velocity = a.angular_velocity.lerp(b.angular_velocity, u);
            let at = Kinematics {
                position,
                rotation: a.rotation.slerp(b.rotation, u).normalize(),
                velocity,
                angular_velocity,
                turning: angular_velocity,
            };
            (at, after - 1, since)
        }
        _ => (states[0].kinematics(), 0, 0.0),
    }
}

/// The position and velocity a share `u` of the way from `a` (moving at `va`) to `b` (at
/// `vb`), `h` seconds apart: the cubic Hermite curve through both.
fn hermite(a: Vec3, va: Vec3, b: Vec3, vb: Vec3, h: f32, u: f32) -> (Vec3, Vec3) {
    let (u2, u3) = (u * u, u * u * u);
    let position = a * (2.0 * u3 - 3.0 * u2 + 1.0)
        + va * h * (u3 - 2.0 * u2 + u)
        + b * (-2.0 * u3 + 3.0 * u2)
        + vb * h * (u3 - u2);
    let velocity = (a * (6.0 * u2 - 6.0 * u)
        + va * h * (3.0 * u2 - 4.0 * u + 1.0)
        + b * (-6.0 * u2 + 6.0 * u)
        + vb * h * (3.0 * u2 - 2.0 * u))
        / h;
    (position, velocity)
}

/// How far over the ground the lowest point of each of a car's tires is (m; pressed into
/// it: negative), the car's chassis frame at `position`, turned `rotation`, its wheels as
/// `wheels` say; and where those points are.
fn clearances(
    terrain: &Terrain,
    looks: &Looks,
    (position, rotation): (Vec3, Quat),
    wheels: &[WheelMotion; 4],
) -> ([f32; 4], [Vec3; 4]) {
    let points: [Vec3; 4] = std::array::from_fn(|corner| {
        let pose = looks.corner_pose(corner, wheels);
        position + rotation * pose.contact_point(looks.axles[corner / 2].radius)
    });
    // (The height alone: `ground`'s to the bit, `the_ground_is_what_it_was_to_the_bit`.)
    let over = points.map(|p| p.y - terrain.height_under(Vec3::new(p.x, p.y + STANDING, p.z)));
    (over, points)
}

/// How a car in `state` stands on the ground (each tire's clearance, see `clearances`),
/// if it stands on its wheels.
fn stance(terrain: &Terrain, looks: &Looks, state: &CarState) -> Option<[f32; 4]> {
    if (state.rotation * Vec3::Y).y < UPRIGHT {
        return None;
    }
    let at = (state.position, state.rotation);
    let (over, _) = clearances(terrain, looks, at, &state.motion.wheels);
    over.iter()
        .all(|over| over.abs() <= STANDING)
        .then_some(over)
}

/// `pose` (of a car with `looks`, its wheels as `wheels` say) lifted and tilted so that
/// its tires are `stance` over the ground under them (as nearly as a rigid car's four
/// can be): where it's drawn, a car stands on the ground as it did where the server had
/// it, whatever the way there and the body's springs did to its height, pitch and roll
/// as it was carried on. `None` where that's far from `pose` (not the ground it stood on).
fn seat(
    terrain: &Terrain,
    looks: &Looks,
    pose: (Vec3, Quat),
    wheels: &[WheelMotion; 4],
    stance: &[f32; 4],
) -> Option<(Vec3, Quat)> {
    let (over, points) = clearances(terrain, looks, pose, wheels);
    // The plane (a lift and a slope along x and z) nearest what each tire is to rise by.
    // (A tire over a step its wheel hasn't met yet where the state is from, a kerb, so
    // lifts the body a little early; the plane through the other three that moves the
    // car least was tried, and left tires deep in road edges the car drives along.)
    let (mut sums, mut moments) = (Mat3::ZERO, Vec3::ZERO);
    for ((over, point), stance) in over.iter().zip(points).zip(stance) {
        let arm = Vec3::new(1.0, point.x - pose.0.x, point.z - pose.0.z);
        sums += Mat3::from_cols(arm * arm.x, arm * arm.y, arm * arm.z);
        moments += arm * (stance - over);
    }
    if sums.determinant().abs() < 1e-6 {
        return None;
    }
    let fit = sums.inverse() * moments;
    // (A point `d` from the centre rises by (tilt × d).y = tilt.z d.x − tilt.x d.z.)
    let tilt = Vec3::new(-fit.z, 0.0, fit.y);
    let fits = fit.is_finite() && fit.x.abs() <= MOST_SEAT.0 && tilt.length() <= MOST_SEAT.1;
    fits.then(|| {
        (
            pose.0 + Vec3::Y * fit.x,
            (Quat::from_scaled_axis(tilt) * pose.1).normalize(),
        )
    })
}

/// Where a car is drawn: moving as it's predicted to and closing on where that is, so a
/// new state that disagrees with the last doesn't make it jump; standing on the ground
/// (`seat`) the way its latest state did.
#[derive(Default)]
struct Drawn {
    pose: Option<(Vec3, Quat)>,
    /// Its wheels' travel as drawn (each lower arm's angle).
    arms: Option<[f32; 4]>,
    /// How far over the ground its tires are drawn, while it stands on its wheels.
    stance: Option<[f32; 4]>,
}

impl Drawn {
    /// Where to draw it now, `dt` after last time, with it predicted to be `at`.
    fn follow(&mut self, at: &Kinematics, dt: f32) -> (Vec3, Quat) {
        let pose = match self.pose {
            Some((position, rotation)) if position.distance(at.position) < SNAP => {
                let position = position + at.velocity * dt;
                let rotation = Quat::from_scaled_axis(at.turning * dt) * rotation;
                let closing = 1.0 - maths::exp(-dt / SMOOTHING);
                (
                    position.lerp(at.position, closing),
                    rotation.slerp(at.rotation, closing).normalize(),
                )
            }
            _ => {
                // (Somewhere else: as it is there.)
                (self.arms, self.stance) = (None, None);
                (at.position, at.rotation)
            }
        };
        self.pose = Some(pose);
        pose
    }

    /// `pose` (from `follow`) with the car standing on the ground, `dt` after last time:
    /// its `wheels`' travel closes on what they are (the latest state's, which come in
    /// steps), and with `stance` (its looks, and how that state stands on the ground:
    /// none in the air, on its roof, too far off to tell) it's seated so that its tires'
    /// clearances close on that stance's. Not seated where no view saw it last frame
    /// (`seen` false: out of sight, hidden; its drawn stance still closes on the latest),
    /// so a car coming into view is seated from its second frame in sight.
    fn stand(
        &mut self,
        terrain: &Terrain,
        pose: (Vec3, Quat),
        wheels: &mut [WheelMotion; 4],
        stance: Option<(&Looks, [f32; 4])>,
        seen: bool,
        dt: f32,
    ) -> (Vec3, Quat) {
        let closing = 1.0 - maths::exp(-dt / STANCE_SMOOTHING);
        let arms = self
            .arms
            .get_or_insert(wheels.each_ref().map(|wheel| wheel.theta));
        for (arm, wheel) in arms.iter_mut().zip(wheels.iter_mut()) {
            *arm += (wheel.theta - *arm) * closing;
            wheel.theta = *arm;
        }
        let Some((looks, stance)) = stance else {
            self.stance = None;
            return pose;
        };
        // (Coming down on its wheels: from how it's drawn now.)
        let drawn = match (&mut self.stance, seen) {
            (Some(drawn), _) => drawn,
            (None, true) => self.stance.insert({
                let (over, _) = clearances(terrain, looks, pose, wheels);
                over.map(|over| over.clamp(-STANDING, 2.0 * STANDING))
            }),
            (None, false) => return pose,
        };
        for (drawn, stance) in drawn.iter_mut().zip(stance) {
            *drawn += (stance - *drawn) * closing;
        }
        if !seen {
            return pose;
        }
        let pose = seat(terrain, looks, pose, wheels, drawn).unwrap_or(pose);
        self.pose = Some(pose);
        pose
    }
}

/// Remote cars not heard of for a while are out of range.
fn remove_cars(mut commands: Commands, time: Res<Time<Real>>, cars: Query<(Entity, &RemoteCar)>) {
    let now = now(&time);
    for (entity, car) in &cars {
        if now - car.heard > GONE {
            commands.entity(entity).despawn();
        }
    }
}

/// Off a server, the cars it sent go (the traffic and the other players').
fn forget_cars(
    mut commands: Commands,
    connection: Option<Res<Connection>>,
    remote: Query<Entity, With<RemoteCar>>,
) {
    if !connection.is_some_and(|c| matches!(c.status, Status::Joined { .. })) {
        for entity in &remote {
            commands.entity(entity).despawn();
        }
    }
}

/// Whether the game wants our car to be a ghost (stopped at a shop, or in one); it stays
/// one after that while it overlaps another car, so cars leaving a shop together aren't
/// thrown apart.
#[derive(Resource, Default)]
pub struct WantsGhost(pub bool);

/// The systems that write `WantsGhost` (the shops' `arrive`, then the events' lobby's,
/// which may set again what the shops' cleared): `haunt` reads it only after them all.
/// Unordered, the threads ran it between them on some frames and not others, and our car
/// flickered between a ghost and not.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Wishing;

/// Whether the other players' cars are ghosts to ours (a race without contact): drawn half
/// transparent, run into by nothing; traffic still counts. Their games do the same with
/// ours. (In a round's realm every player's car shows its name and traffic none, which
/// is how they're told apart.)
#[derive(Resource, Default)]
pub struct GhostPlayers(pub bool);

/// Makes our car a ghost, or not, as `WantsGhost` and the cars around it say.
fn haunt(
    mut commands: Commands,
    (wants, spectating): (Res<WantsGhost>, Option<Res<Spectating>>),
    cars: Query<(Entity, &Car, Has<Ghost>)>,
    remote: Query<(&RemoteCar, &Bulk)>,
) {
    if let Ok((entity, car, ghost)) = cars.single() {
        let overlapping = || {
            let hull = car.setup.hull.placed(car.body.position, car.body.rotation);
            (remote.iter()).any(|(other, bulk)| {
                (other.body.as_ref()).is_some_and(|body| {
                    let other = bulk.hull.placed(body.position, body.rotation);
                    hull.contact(&other).is_some()
                })
            })
        };
        let wanted = wants.0
            || spectating.as_ref().is_some_and(|s| s.0.is_some())
            || (ghost && overlapping());
        if wanted && !ghost {
            commands.entity(entity).insert(Ghost);
        } else if !wanted && ghost {
            commands.entity(entity).remove::<Ghost>();
        }
    }
}

/// The remote cars that can be run into (not ghosts).
pub(super) type SolidCars<'w, 's> =
    Query<'w, 's, (&'static RemoteCar, &'static Bulk), Without<Ghost>>;

/// What our car meets: remote cars or trains, with their boxes.
type Met = Vec<(CarId, RigidBody, Obb)>;

/// Our car pushes itself off the remote cars it runs into. Those aren't moved for
/// good (the other player's game pushes theirs off ours, the server its traffic), but are
/// taken to move as pushed until the server's word shows how they did (`Kick`). Ghosts,
/// ours or theirs, run into nothing.
fn push_off_remote_cars(
    (connection, terrain, railway): (Res<Connection>, Res<Terrain>, Option<Res<Railway>>),
    mut cars: Query<&mut Car, (Without<Ghost>, Without<ServerDriven>)>,
    mut remote: Query<(&mut RemoteCar, &Bulk), Without<Ghost>>,
    mut met: Local<(Met, Met)>,
) {
    let (others, trains) = &mut *met;
    others.clear();
    others.extend(
        (remote.iter()).filter_map(|(car, bulk)| Some((car.id, car.body.clone()?, bulk.hull))),
    );
    // The trains, as the server meets them.
    if let (Some(step), Some(railway), Ok(mut car)) = (
        connection.last_step(),
        railway.as_deref(),
        cars.single_mut(),
    ) {
        trains.clear();
        trains_at(&connection, &terrain, railway, step, trains);
        push_off(&mut car, trains, sim::STEP, |car, touch| {
            car.knocks += touch.impulse / car.body.mass;
        });
    }
    if let Ok(mut car) = cars.single_mut() {
        push_off(&mut car, others, sim::STEP, |car, touch| {
            car.knocks += touch.impulse / car.body.mass;
            let Some((mut other, _)) = remote.iter_mut().find(|(other, _)| other.id == touch.id)
            else {
                return;
            };
            let kick = Kick {
                time: other.met,
                velocity: touch.velocity,
                angular_velocity: touch.angular_velocity,
            };
            other.kicks.push(kick);
            if let Some(body) = &mut other.body {
                body.velocity += kick.velocity;
                body.angular_velocity += kick.angular_velocity;
            }
        });
    }
}

/// Our car touching a remote car: how hard (the impulse, N·s) and how that changed the
/// remote car's velocities.
struct Touch {
    id: CarId,
    impulse: f32,
    velocity: Vec3,
    angular_velocity: Vec3,
}

/// Pushes `car` off the `others` (bodies with their boxes) it runs into, which aren't
/// moved: `touched` is told which it touched, and how, in order.
fn push_off(
    car: &mut Car,
    others: &[(CarId, RigidBody, Obb)],
    dt: f32,
    mut touched: impl FnMut(&mut Car, Touch),
) {
    let bodies = others.iter().map(|(_, body, hull)| (body, hull));
    sim::push_off(car, bodies, dt, |car, i, impulse, body| {
        let (id, before, _) = &others[i];
        let touch = Touch {
            id: *id,
            impulse,
            velocity: body.velocity - before.velocity,
            angular_velocity: body.angular_velocity - before.angular_velocity,
        };
        touched(car, touch);
    });
}

/// The remote cars our car runs into in our step `step` (not ghosts), where they are as
/// of it: for driving steps again (`predict::reconcile`), as they were driven the first
/// time. Into `out`, in place of what was in it.
pub(super) fn others_at(
    connection: &Connection,
    (step, heard): (u32, f64),
    remote: &SolidCars,
    out: &mut Vec<(CarId, RigidBody, Obb)>,
) {
    out.clear();
    out.extend(remote.iter().filter_map(|(car, bulk)| {
        let body = car.body_at(connection, bulk, step, heard)?;
        Some((car.id, body, bulk.hull))
    }));
}

/// What stands for a train among the remote cars (`push_off`): no car has it, so no
/// kick is kept for it.
const TRAIN: CarId = CarId::MAX;

/// The trains in our step `step`, where the server has them then (see `crate::rail`):
/// solid as the remote cars, but never pushed. Added to `out`.
pub(super) fn trains_at(
    connection: &Connection,
    terrain: &Terrain,
    railway: &Railway,
    step: u32,
    out: &mut Vec<(CarId, RigidBody, Obb)>,
) {
    let (Some(clock), Some(time)) = (connection.server_clock, connection.step_time(step)) else {
        return;
    };
    let hull = crate::rail::Train::hull();
    out.extend((railway.each_train(terrain, &clock, time)).map(|train| (TRAIN, train.body, hull)));
}

/// The end of a step driven again: `car` meets the remote cars (`others_at` the step).
/// Nothing's heard of it: the crashes were heard as it was first driven.
pub(super) fn meet_again(car: &mut Car, others: &[(CarId, RigidBody, Obb)]) {
    push_off(car, others, sim::STEP, |_, _| {});
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Spawn;

    /// A state of a car on a circle of `radius` around the origin at `speed`, braking at
    /// `braking`, `time` into it (and its speed then).
    fn on_circle(radius: f32, speed: f32, braking: f32, time: f64) -> CarState {
        let t = time as f32;
        let speed = speed - braking * t;
        let angle = (speed + braking * t / 2.0) * t / radius;
        let yaw_rate = speed / radius;
        let rotation = Quat::from_rotation_y(angle);
        // Starts at (radius, 0, 0) heading -z, turning left (around +y).
        let position = Vec3::new(radius * maths::cos(angle), 0.0, -radius * maths::sin(angle));
        CarState {
            time,
            position,
            rotation,
            velocity: rotation * Vec3::new(0.0, 0.0, -speed),
            angular_velocity: Vec3::new(0.0, yaw_rate, 0.0),
            motion: Motion::default(),
            ghost: false,
            scripted: false,
            wake: true,
            heli: None,
            rocket: None,
        }
    }

    #[test]
    fn a_car_braking_in_a_bend_is_predicted_along_it() {
        // 20 m/s on a 60 m bend, braking at 4 m/s², states 3 a second (far away).
        let states = VecDeque::from([
            on_circle(60.0, 20.0, 4.0, 0.0),
            on_circle(60.0, 20.0, 4.0, 1.0 / 3.0),
        ]);
        for ahead in [0.1, 0.3, 0.6] {
            let time = 1.0 / 3.0 + ahead;
            let (predicted, _) = predict(&states, time);
            let truth = on_circle(60.0, 20.0, 4.0, time);
            let off = predicted.position.distance(truth.position);
            // Straight on at the same speed, as before, for comparison.
            let latest = states[1];
            let straight = latest.position + latest.velocity * ahead as f32;
            println!(
                "{ahead} s ahead: {off:.3} m off (straight on: {:.2} m)",
                straight.distance(truth.position)
            );
            assert!(off < 0.1, "{off}");
        }
    }

    /// A car braking hard at 30 m/s, its nose diving at 0.4 rad/s: carried on, it neither
    /// dives on nor drives down into the road; one tumbling does go on tumbling.
    #[test]
    fn a_body_moving_on_its_springs_isnt_carried_on_as_if_it_tumbled() {
        let state = |pitching: f32| CarState {
            time: 0.0,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            velocity: Vec3::new(0.0, 0.0, -30.0),
            angular_velocity: Vec3::new(-pitching, 0.3, 0.0),
            motion: Motion::default(),
            ghost: false,
            scripted: false,
            wake: true,
            heli: None,
            rocket: None,
        };
        let pitch = |at: &Kinematics| maths::asin((at.rotation * Vec3::NEG_Z).y);
        let (diving, _) = predict(&VecDeque::from([state(0.4)]), 0.27);
        assert!(diving.position.y.abs() < 1e-4, "{}", diving.position.y);
        assert!(pitch(&diving).abs() < 1e-4, "{}", pitch(&diving));
        // It still turns as it did, and is run into as it moves.
        let turned = (diving.rotation * Vec3::NEG_Z).x;
        assert!(
            (turned + maths::sin(0.3f32 * 0.27)).abs() < 1e-3,
            "{turned}"
        );
        assert_eq!(diving.angular_velocity, state(0.4).angular_velocity);
        let (tumbling, _) = predict(&VecDeque::from([state(4.0)]), 0.27);
        assert!(pitch(&tumbling) < -0.9, "{}", pitch(&tumbling));
    }

    /// The start car standing at `at` (it's dropped there and comes to rest).
    fn standing(terrain: &Terrain, at: Vec2, yaw: f32) -> Car {
        use crate::car::CarSetup;
        let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), terrain, at.x, at.y, yaw);
        for _ in 0..240 {
            sim::step_car(&mut car, terrain, sim::STEP);
        }
        car
    }

    /// A car drawn 5 cm too high, nose up and leaning, is seated so that its tires are
    /// over the ground as its state's were; on Gerach's hills too, there for the time it
    /// takes.
    #[test]
    fn a_car_is_seated_on_the_ground_as_its_state_stood_on_it() {
        for (name, terrain) in [("flat", Terrain::flat()), ("Gerach", Terrain::baked())] {
            let (at, yaw) = match terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0).first() {
                Some(&spot) if name == "Gerach" => spot,
                _ => (Vec2::ZERO, 0.0),
            };
            let car = standing(&terrain, at, yaw);
            let looks = Looks::of(&car.setup);
            let wheels = Motion::of(&car).wheels;
            let pose = (car.body.position, car.body.rotation);
            let (stood, _) = clearances(&terrain, &looks, pose, &wheels);
            assert!(stood.iter().all(|over| over.abs() < 0.05), "{stood:?}");
            let off = (
                pose.0 + Vec3::Y * 0.05,
                Quat::from_scaled_axis(pose.1 * Vec3::new(0.03, 0.0, 0.02)) * pose.1,
            );
            let clock = std::time::Instant::now();
            let mut seated = off;
            for _ in 0..1000 {
                seated = seat(&terrain, &looks, off, &wheels, &stood).expect("seated");
            }
            let each = clock.elapsed().as_secs_f64() * 1e6 / 1000.0;
            let (over, _) = clearances(&terrain, &looks, seated, &wheels);
            let worst = (over.iter().zip(stood))
                .map(|(over, stood)| (over - stood).abs())
                .fold(0.0, f32::max);
            println!("{name}: seated to {:.2} mm in {each:.1} µs", worst * 1000.0);
            assert!(worst < 0.002, "{name}: {worst} m off");
            // It isn't moved along the ground or turned about its upright axis.
            assert!(seated.0.xz().distance(pose.0.xz()) < 1e-5);
            let heading = |rotation: Quat| (rotation * Vec3::NEG_Z).xz().normalize();
            assert!(heading(seated.1).distance(heading(pose.1)) < 2e-3);
        }
        // Far from the ground it stood on, it's left as it is.
        let terrain = Terrain::flat();
        let car = standing(&terrain, Vec2::ZERO, 0.0);
        let (looks, wheels) = (Looks::of(&car.setup), Motion::of(&car).wheels);
        let high = (car.body.position + Vec3::Y * 2.0, car.body.rotation);
        assert!(seat(&terrain, &looks, high, &wheels, &[0.0; 4]).is_none());
        let state = |lift: f32, rotation: Quat| CarState {
            time: 0.0,
            position: car.body.position + Vec3::Y * lift,
            rotation,
            velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            motion: Motion::of(&car),
            ghost: false,
            scripted: false,
            wake: true,
            heli: None,
            rocket: None,
        };
        // In the air or on its roof, a car doesn't stand on its wheels.
        assert!(stance(&terrain, &looks, &state(0.0, car.body.rotation)).is_some());
        assert!(stance(&terrain, &looks, &state(0.3, car.body.rotation)).is_none());
        let rolled = car.body.rotation * Quat::from_rotation_z(2.0);
        assert!(stance(&terrain, &looks, &state(0.0, rolled)).is_none());
    }

    #[test]
    fn a_scripted_car_is_shown_on_its_way_between_its_states() {
        // Braking hard in a tight bend, states 30 a second: what dead reckoning overshoots.
        let states: VecDeque<CarState> = (0..KEPT)
            .map(|n| CarState {
                scripted: true,
                ..on_circle(15.0, 10.0, 6.0, n as f64 / 30.0)
            })
            .collect();
        let car = RemoteCar {
            id: 1,
            states,
            heard: 0.0,
            body: None,
            met: 0.0,
            ahead: 0.0,
            kicks: Vec::new(),
            drawn: Drawn::default(),
            stance: None,
        };
        let latest = car.states.back().unwrap().time;
        let mut worst: f32 = 0.0;
        for n in 0..=30 {
            let time = latest - SCRIPTED_DELAY + f64::from(n) * SCRIPTED_DELAY / 30.0;
            let (shown, from, since) = car.at(time);
            let truth = on_circle(15.0, 10.0, 6.0, time);
            worst = worst.max(shown.position.distance(truth.position));
            assert!((car.states[from].time + f64::from(since) - time).abs() < 1e-6);
        }
        assert!(worst < 0.005, "{worst} m off its way");
        // Past its latest state it's carried on only so far.
        let (held, ..) = car.at(latest + 1.0);
        let (ahead, ..) = car.at(latest + SCRIPTED_AHEAD);
        assert_eq!(held.position, ahead.position);
    }

    /// A car's state each simulation step for 10 s, `speed` m/s, heading as `heading`
    /// says at each step (a unit vector in x, z), at `position` (its middle): sent turning
    /// at that step's turn, as traffic is (`traffic::driver`).
    fn driven(speed: f32, mut place: impl FnMut(f32) -> (Vec2, Vec2)) -> Vec<CarState> {
        let dt = sim::STEP;
        let mut was = None;
        (0..1200)
            .map(|n| {
                let (middle, heading) = place(n as f32 * dt);
                let old = was.replace(heading).unwrap_or(heading);
                let rotation = Quat::from_rotation_y(maths::atan2(-heading.x, -heading.y));
                CarState {
                    time: f64::from(n) * f64::from(dt),
                    position: Vec3::new(middle.x, 0.0, middle.y),
                    rotation,
                    velocity: rotation * Vec3::new(0.0, 0.0, -speed),
                    angular_velocity: Vec3::new(0.0, -old.angle_to(heading) / dt, 0.0),
                    motion: Motion::default(),
                    ghost: false,
                    scripted: false,
                    wake: true,
                    heli: None,
                    rocket: None,
                }
            })
            .collect()
    }

    /// Traffic at `speed` m/s round a bend of `radius` m, its lane's line a polyline with
    /// points every `spacing` m: its front axle on the line, the rear dragged after it.
    fn traffic_in_bend(speed: f32, radius: f32, spacing: f32) -> Vec<CarState> {
        let wheelbase = 2.6;
        let point = |s: f32| {
            let angle = s / radius;
            Vec2::new(radius * maths::cos(angle), -radius * maths::sin(angle))
        };
        let on_line = move |s: f32| {
            let i = (s / spacing).floor();
            point(i * spacing).lerp(point((i + 1.0) * spacing), s / spacing - i)
        };
        let mut rear = on_line(0.0);
        driven(speed, move |t| {
            let front = on_line(wheelbase + speed * t);
            rear = front - (front - rear).normalize() * wheelbase;
            ((front + rear) / 2.0, (front - rear).normalize())
        })
    }

    /// A car someone drives at `speed` m/s, turning at `yaw_rate(t)` (rad/s, left).
    fn steered(speed: f32, yaw_rate: impl Fn(f32) -> f32) -> Vec<CarState> {
        let (mut at, mut angle) = (Vec2::ZERO, 0.0);
        driven(speed, move |t| {
            angle += yaw_rate(t) * sim::STEP;
            let heading = Vec2::new(-maths::sin(angle), -maths::cos(angle));
            at += heading * speed * sim::STEP;
            (at, heading)
        })
    }

    /// How far to the side a car is dead reckoned `ahead` s past each of its states sent
    /// every `every` steps (rms, m): from its latest state alone (turning as it's sent) and
    /// from those kept (as the game keeps them).
    fn sideways(states: &[CarState], every: usize, ahead: f32) -> (f32, f32) {
        let steps = (ahead / sim::STEP).round() as usize;
        let (mut alone, mut kept, mut n) = (0.0, 0.0, 0);
        for i in (every * KEPT..states.len() - steps).step_by(every) {
            let truth = &states[i + steps];
            let side = truth.rotation * Vec3::X;
            let off = |kept: VecDeque<CarState>| {
                let (at, _) = predict(&kept, truth.time);
                (at.position - truth.position).dot(side)
            };
            let all = (0..KEPT).rev().map(|k| states[i - k * every]).collect();
            let (a, b) = (off(VecDeque::from([states[i]])), off(all));
            alone += a * a;
            kept += b * b;
            n += 1;
        }
        ((alone / n as f32).sqrt(), (kept / n as f32).sqrt())
    }

    /// Traffic turns at one step's turn (a pulse at each corner of its lane's line, none
    /// between): carried on with how it turned and moved sideways over its last few
    /// states instead, it's swung far less from side to side, the less the further it's
    /// carried on. A car someone drives (turning smoothly, sent as it turns) is carried
    /// on a little worse near (lagging by half of `TURN_SPAN`), worse far (half the time
    /// between states).
    #[test]
    fn traffic_is_dead_reckoned_along_its_bend() {
        use std::f32::consts::TAU;
        // 35 m/s round a 600 m bend, its line's points every 4 m; a car swerving between
        // lanes, one steered sharply in and out of bends; states 30 a second (near) and 3
        // (far).
        let traffic = traffic_in_bend(35.0, 600.0, 4.0);
        let swerving = steered(35.0, |t| 0.1 * maths::cos(TAU * t / 3.0));
        let sharply = steered(35.0, |t| match t % 3.0 {
            t if t < 1.0 => 0.0,
            t if t < 1.15 => 2.0 * (t - 1.0),
            t if t < 2.0 => 0.3,
            t if t < 2.15 => 0.3 - 2.0 * (t - 2.0),
            _ => 0.0,
        });
        for (every, most) in [(4, 1.8), (40, 3.0)] {
            for ahead in [0.2, 0.5, 0.8] {
                let (alone, kept) = sideways(&traffic, every, ahead);
                print!(
                    "every {every} steps, {ahead} s ahead: traffic {alone:.3} m from its \
                     latest state, {kept:.3} m from its last few"
                );
                assert!(kept < alone / 2.0 + 0.005, "traffic {kept} m");
                for (name, states) in [("swerving", &swerving), ("sharply", &sharply)] {
                    let (alone, kept) = sideways(states, every, ahead);
                    print!("; {name} {alone:.3} m, {kept:.3} m");
                    assert!(kept < alone * most + 0.005, "{name} {kept} m");
                }
                println!();
            }
        }
    }

    #[test]
    fn a_car_braking_to_a_stop_stays_stopped() {
        let state = |time: f64, speed: f32| CarState {
            time,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            velocity: Vec3::new(0.0, 0.0, -speed),
            angular_velocity: Vec3::new(0.0, 0.2, 0.0),
            motion: Motion::default(),
            ghost: false,
            scripted: false,
            wake: true,
            heli: None,
            rocket: None,
        };
        // 2 m/s, braking at 6 m/s²: stopped after 1/3 s, 0.33 m on.
        let states = VecDeque::from([state(0.0, 3.0), state(1.0 / 6.0, 2.0)]);
        let (stopped, _) = predict(&states, 1.0 / 6.0 + PREDICT);
        assert_eq!(stopped.velocity, Vec3::ZERO);
        assert_eq!(stopped.angular_velocity, Vec3::ZERO);
        let travelled = stopped.position.length();
        assert!((0.3..0.36).contains(&travelled), "{travelled}");
    }

    #[test]
    fn the_clock_stays_with_the_quickest_delivery_however_much_comes() {
        // A server 1000 s ahead of us sends 20 cars' states 30 times a second, two
        // messages each time; they take 50 ms at best and up to 40 ms more.
        let mut clock = ClockOffset::default();
        let mut random = 12345u32;
        let mut jitter = || {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(random >> 8) / f64::from(1u32 << 24) * 0.04
        };
        let mut delay = 0.05;
        let mut worst = 0.0f64;
        for sent in 0..30 * 40 {
            let then = 1000.0 + f64::from(sent) / 30.0;
            for _message in 0..2 {
                let now = then - 1000.0 + delay + jitter();
                for _car in 0..10 {
                    clock.heard(then, now);
                }
                if (30 * 10..30 * 20).contains(&sent) {
                    // How much later than the quickest delivery it shows them.
                    let late = (now + 1000.0 - delay) - clock.their(now).unwrap();
                    worst = worst.max(late);
                }
            }
            if sent == 30 * 20 {
                // The route gets 20 ms slower for good.
                delay += 0.02;
            }
        }
        // Its idea of the server's time stays within a few ms of the quickest delivery
        // (a rule per sample sat near the middle of the jitter).
        assert!(worst < 0.006, "{worst}");
        // And it followed the slower route (20 ms in 4 s, it had 20).
        let (offset, _) = clock.0.unwrap();
        assert!((offset - (-1000.0 + 0.07)).abs() < 0.006, "{offset}");
    }

    #[test]
    fn a_car_drawn_closes_on_a_correction_without_jumping() {
        let mut drawn = Drawn::default();
        let mut at = Kinematics {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            velocity: Vec3::new(0.0, 0.0, -10.0),
            angular_velocity: Vec3::ZERO,
            turning: Vec3::ZERO,
        };
        let dt = 1.0 / 60.0;
        drawn.follow(&at, dt);
        // A new state puts it a metre further on.
        at.position.z -= 1.0;
        let mut was = Vec3::ZERO;
        for frame in 1..=30 {
            at.position += at.velocity * dt;
            let (position, _) = drawn.follow(&at, dt);
            let step = was.distance(position);
            assert!(step < 10.0 * dt + 0.2, "frame {frame}: moved {step} m");
            was = position;
        }
        // Half a second on (five time constants), it's there.
        assert!(
            was.distance(at.position) < 0.01,
            "{}",
            was.distance(at.position)
        );
    }
}
