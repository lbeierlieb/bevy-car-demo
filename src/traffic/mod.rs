//! Traffic: cars driving the roads around the players' cars.
//!
//! They aren't simulated like the player's car. A driver follows a route through the road
//! network (`network.rs`), picking a way at random at each junction (only the legal ways
//! on one-way roads; where one ends at the map's edge its route ends and it goes there,
//! `TrafficCar::gone`); the front axle runs
//! along the lane (each leg's through lane, or its turn lane where the route turns that
//! way at its end: `choices`), the rear axle is dragged after it, and the body sits on the ground
//! under the wheels. The speed follows the limits, slowing for bends and junctions
//! ahead, and keeps a distance to whatever is in the lane ahead (the intelligent driver
//! model; only what reaches into its own path counts, so a car waiting in a turn lane
//! doesn't hold up the through lane, but one moving over follows a car already there), no quicker than the engine pulls in the gear the driver's in (`powertrain.rs`,
//! which also runs the engine for its sound). Any knock against another car (or the player's) ends the drive: the car is a
//! loose rigid body on its box from then on, sliding and tumbling to a stop. Cars come
//! and go out of sight around the players (every `Anchor`, the server's players), as many as
//! the roads around them want at the time of day (`density.rs`).
//! Before a narrow part (`network::Narrows`: a single-lane stretch) a driver waits at its
//! waiting line while someone inside comes the other way or someone at the other end came
//! first (`approaching`, `admit`; user's decisions: no side has priority, the sides take
//! turns, and traffic doesn't hold back for a player driving in). At junctions drivers give
//! way by the rules `junctions.rs` works out (`yielding`, `give_way`): one that gives way
//! waits where it would until it's through before anyone with priority gets there (and
//! any player's car: traffic never counts on a player giving way); at a roundabout the
//! ring goes first. At a junction with traffic lights (`lights.rs`) its legs take turns:
//! drivers are held on red and on amber if they can stop (players aren't held).
//! Drivers come in temperaments (`Temperament`: calm to keen, some aggressive) and pass
//! slower ones and anything standing in their lane on two-way roads (`overtaking.rs`). On
//! the motorway they keep right, change lanes to pass, merge and leave by the ramps
//! (`motorway.rs`). Lorries (`lorry.rs`) drive the motorway's carriageways only, slower,
//! in the right lane; tractors (`tractor.rs`) are rare on country roads and slow, and
//! now and then one works a field (`fields.rs`); neither is a catalogue car, so others
//! see them as a `Rig`.
//! `TrafficPlugin` is the simulation, which only a server has; a player gets its cars like any other car the server sends.
//! `NetworkPlugin` is the road network, which players use too. Each car also has the `Looks` and `Motion` of its chassis as it
//! leaves the factory (`show`), so it's drawn (and sent to players) like any other car.

mod backing;
mod breakdown;
mod density;
mod driver;
mod fields;
mod hazards;
mod horns;
pub mod junctions;
pub mod lights;
mod lorry;
mod motorway;
mod narrows;
pub mod network;
mod overtaking;
pub mod parked;
mod path;
mod powertrain;
mod railway;
mod spawn;
mod temperament;
mod tractor;
mod yielding;

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;

use crate::body::Wheels;
use crate::car::{CarSetup, body_box};
use crate::catalogue::{Current, Shared};
use crate::looks::{Lamps, Looks, Motion, Rig, WheelMotion};
use crate::physics::GRAVITY;
use crate::physics::collision::{self, Contact, GROUND, OBSTACLE, Obb};
use crate::physics::rigid_body::RigidBody;
use crate::terrain::Terrain;
use density::*;
use driver::*;
use narrows::*;
use network::{Across, AtLine, LaneChoice, Leg, Network};
use path::*;
use powertrain::{Powertrain, Shifter};
use spawn::*;
use temperament::*;
use yielding::*;

/// The most traffic cars around a player by default (fewer where the roads around want
/// fewer, `density.rs`), and the most a server may ask for (its load).
pub const DEFAULT_CARS: usize = 30;
pub const MOST_CARS: usize = 60;
/// Cars appear this far from the player (closer only when the game starts, before
/// anything is seen), and go once they're farther than this, or this when crashed (m).
const SPAWN_NEAR: f32 = 260.0;
const SPAWN_FIRST: f32 = 50.0;
const SPAWN_FAR: f32 = 550.0;
const DESPAWN: f32 = 700.0;
const DESPAWN_CRASHED: f32 = 350.0;
/// No car appears closer than this to another (m)...
const SPAWN_GAP: f32 = 30.0;
/// ... nor on the motorway closer than it goes in this long (s).
const SPAWN_TIME: f32 = 2.5;
/// Too many cars round a player are more than it wants by a car per this many it wants:
/// slack so a player moving on doesn't make cars go and come.
const SLACK: usize = 10;
/// Where cars may appear: a spot every so far along the roads (m).
const SPAWN_STEP: f32 = 30.0;
/// ... and on a slip road at least this far behind the line where it joins a carriageway
/// with no merge lane (m).
const JOIN_SPAWN: f32 = 2.0;
/// Cars per km and lane driven at the day's level, by `density::Busy` (user's decision:
/// the motorway the busiest, then the bigger roads, village streets few; the numbers are
/// guesses), and the share of the rush hours' extra each gets.
const DENSITY: [f32; 8] = [5.0, 1.5, 4.0, 3.0, 2.0, 1.0, 0.3, 0.0];
const RUSH_SHARE: [f32; 8] = [1.0, 1.0, 1.0, 1.0, 0.8, 0.6, 0.4, 0.0];
/// The day's level of traffic through the day (hour, level; between them linearly):
/// quiet at night, 1 from late morning through the afternoon (user's decision: the
/// night quiet).
const DAY_LEVELS: [(f32, f32); 9] = [
    (0.0, 0.15),
    (4.5, 0.1),
    (6.0, 0.5),
    (8.0, 0.9),
    (10.0, 1.0),
    (16.0, 1.0),
    (19.0, 0.75),
    (22.0, 0.35),
    (24.0, 0.15),
];
/// The rush hours on top (user's decision: the mornings and evenings busier): peak hour,
/// spread (h) and how much more at the peak (of the day's level 1).
const RUSH: [(f32, f32, f32); 2] = [(7.5, 0.8, 0.6), (17.0, 1.1, 0.5)];

/// How far ahead a driver plans the route and looks for bends and limits, and for cars
/// to follow (m).
const LOOKAHEAD: f32 = 200.0;
const FOLLOW_RANGE: f32 = 100.0;
/// On a carriageway a driver looks ahead as far as it goes in this long too (s).
const FOLLOW_TIME: f32 = 4.0;
/// Drivers' acceleration, comfortable braking, the hardest braking (m/s²), the time gap
/// they keep, and the gap at a standstill (s, m): the intelligent driver model.
const ACCELERATION: f32 = 1.4;
const COMFORT_BRAKING: f32 = 2.0;
const HARDEST_BRAKING: f32 = 8.0;
/// Slower than this a driver not pulling away stands on the brake (m/s).
const STANDING: f32 = 0.3;
/// How quickly a driver gets back down to the speed that's allowed when over it (s).
const TRACKING: f32 = 0.3;
const TIME_GAP: f32 = 1.4;
const STANDSTILL_GAP: f32 = 2.5;
/// How hard drivers take bends (sideways, m/s²), and over how far they judge a bend (m).
const CORNERING: f32 = 2.5;
const CHORD: f32 = 5.0;
/// In the wet a driver likes to go this share less for each share of grip the road lost
/// (a guess: about a tenth slower on a soaked road), and in fog goes no faster than it
/// stops within what it sees braking this hard (m/s², times the wet's grip).
const WET_SLOWER: f32 = 0.4;
const SIGHT_BRAKING: f32 = 4.0;
/// On the motorway's carriageways over this far (m): their lines are long straights
/// with kinks of a degree or two at the map's points, gentle bends a short chord would
/// take for sharp ones.
const LONG_CHORD: f32 = 25.0;
/// On slip roads over this far (m): OSM draws their bends with few points, kinks a short
/// chord takes for hairpins.
const RAMP_CHORD: f32 = 12.0;
/// The path has a point at least this often, for the limits along it (m).
const SAMPLE: f32 = network::LIMIT_STEP / 2.0;
/// Corners at junctions are rounded over this much of each lane (m).
const CORNER: f32 = 6.0;
/// A driver signals a turn at a junction sharper than this (rad), from this long before
/// the corner's end but at least this far (s, m), until through it; the way out of the
/// corner is judged over this much of the path past it (m).
const SIGNAL_TURN: f32 = 30.0 * std::f32::consts::PI / 180.0;
const SIGNAL_TIME: f32 = 3.0;
const SIGNAL_LEAD: f32 = 30.0;
const SIGNAL_CHORD: f32 = 10.0;
/// Something reaching nearer the lane than this past the car's side is in the way (m);
/// a car coming the other way only with its middle this near (not one in the other
/// lane, even on a narrow road).
const IN_LANE: f32 = 0.2;
const ONCOMING: f32 = 1.0;
/// Something this much higher or lower than the road (m) is on another level
/// (`Vehicle::on`): well under what roads crossing over each other are apart, well over
/// how high a car flies over a crest.
const LEVEL: f32 = 2.5;
/// No road climbs more than this (m per m, `Vehicle::may_reach`).
const STEEPEST: f32 = 0.2;
/// A driver more than this past a narrow part's waiting line goes on in whatever happens
/// (m): one held there stops with its front bumper at the line.
const COMMITTED: f32 = 0.5;
/// A driver decides whether to go into a narrow part this much before it would start
/// braking for a car standing at the waiting line (m).
const DECIDE: f32 = 10.0;
/// Drivers look out for junctions this far ahead, and for others coming to them (m).
const SEE: f32 = 150.0;
/// A driver giving way waits for those standing (and not let go where they'd wait) only
/// within this of where their ways meet (m; farther back they're held up in a queue); once
/// it has waited this long, not for those who can still stop comfortably, allowing this
/// long to react (they let it in: nobody waits for good) (s).
const STANDING_NEAR: f32 = 8.0;
const PATIENCE: f32 = 15.0;
const REACTION: f32 = 1.0;
/// A driver with priority waits for one going in front of it unless it would get there
/// this long after that one's through (s).
const LET_THROUGH: f32 = 1.0;
/// A player's car heading this near a point where ways meet is heading for it (m).
const PLAYER_MISS: f32 = 4.0;
/// Mixed into a driver's generator state to decide whether it looks at a junction.
const BLIND_HASH: u64 = 0x9e37_79b9_7f4a_7c15;
/// A stop: standing still this near the line counts (m).
const STOPPED_AT: f32 = 3.0;
/// Giving way, a driver wants this much room behind it past where the ways meet (m), and
/// this much more time where they merge (s).
const CLEAR_BEHIND: f32 = 1.0;
/// Someone slower than this counts as standing (m/s); faster than this, as going on at
/// its speed (m/s).
const CRAWLING: f32 = 1.0;
const MOVING: f32 = 3.0;
const MERGE_TIME: f32 = 1.0;
/// A driver following something within the gap it wants and this is held up in a queue (m).
const QUEUED: f32 = 10.0;
/// Some drivers keep below the limit, some go a little over: from the calmest to the
/// keenest (`Temperament::keen`).
const KEEN: (f32, f32) = (0.88, 1.1);
/// The share of drivers that are aggressive (user's decision: some are), and how they
/// drive (`Temperament::aggressive`): the share of the limit they go, their time gap
/// (s), acceleration and comfortable braking (m/s²), how hard they take bends (sideways,
/// m/s²) and how eagerly they shift (`Shifter`: late, with all the engine).
const AGGRESSIVE: f32 = 0.12;
const AGGRESSIVE_SPEED: (f32, f32) = (1.15, 1.35);
const AGGRESSIVE_GAP: f32 = 0.8;
const AGGRESSIVE_ACCELERATION: f32 = 2.8;
const AGGRESSIVE_BRAKING: f32 = 3.0;
const AGGRESSIVE_CORNERING: (f32, f32) = (3.5, 4.0);
const AGGRESSIVE_EAGER: f32 = powertrain::MOST_EAGER;
/// Changing lanes on the motorway (MOBIL, `motorway.rs`): calm to keen drivers'
/// politeness is 0.5 to 0.3, the braking they let the car they move in front of need at
/// most 2 to 3 m/s², their threshold 0.2 to 0.1 m/s², moving over takes 5 to 4.5 s at
/// the speed they set off at (a 4 m lane at 1.5 to 1.7 m/s across at most: under 3° at
/// 120 km/h); all keep right by this (m/s², Kesting's 0.3). Aggressive ones: hardly
/// polite, braking 3 to 6 m/s² (the less careful, the more), little threshold, keeping
/// right less, quicker over (1.9 m/s, 3.2°).
const KEEP_RIGHT: f32 = 0.3;
const AGGRESSIVE_POLITENESS: f32 = 0.05;
const AGGRESSIVE_THRESHOLD: f32 = 0.05;
const AGGRESSIVE_KEEP: f32 = 0.2;
const AGGRESSIVE_CHANGE: f32 = 4.0;
/// Merging onto the motorway drivers speed up this hard at least (m/s², the intelligent
/// driver model's), with all the engine (`Shifter::floored`).
const MERGE_ACCELERATION: f32 = 2.5;
/// Passing, drivers speed up this hard (m/s², the intelligent driver model's; more than any
/// car gives, so as hard as theirs can), with all the engine.
const PASS_ACCELERATION: f32 = 8.0;
/// Lorries (`lorry.rs`): the share of the cars on the motorway's carriageways that are
/// lorries, their cruising speed (m/s; German lorries may go 80 km/h and mostly go a
/// little more), acceleration and comfortable braking (m/s²) and time gap (s). Guesses.
const LORRY_SHARE: f32 = 0.15;
const LORRY_SPEED: f32 = 85.0 / 3.6;
const LORRY_ACCELERATION: f32 = 0.5;
const LORRY_BRAKING: f32 = 1.5;
const LORRY_GAP: f32 = 2.0;
/// Tractors (`tractor.rs`): the chance a car appearing on a country road (secondary,
/// tertiary, unclassified) with fields beside it is a tractor, the most of them on the
/// roads round a player, and their speed (m/s; most go 40 km/h at most, many less).
/// Guesses (user's decision: rare, slow).
const TRACTOR_SHARE: f32 = 0.05;
const ROAD_TRACTORS: usize = 1;
const TRACTOR_SPEED: f32 = 32.0 / 3.6;
const TRACTOR_ACCELERATION: f32 = 0.6;
const TRACTOR_BRAKING: f32 = 1.5;
/// The share of traffic cars painted at a paint shop (the rest in their factory paint).
const PAINTED: f32 = 0.2;
/// A crashed car stops being simulated once it's been this still for this long (m/s,
/// rad/s, s).
const STILL: f32 = 0.05;
const SETTLE_TIME: f32 = 2.0;

/// The most traffic cars around each player (the server's `--traffic`; fewer where the
/// roads around want fewer, `density.rs`), and in the realms that want another number
/// (e.g. none in an event's round without traffic).
#[derive(Resource)]
pub struct Traffic {
    pub cars: usize,
    pub realms: HashMap<Realm, usize>,
}

impl Default for Traffic {
    fn default() -> Self {
        Self {
            cars: DEFAULT_CARS,
            realms: HashMap::new(),
        }
    }
}

impl Traffic {
    /// The most cars around each player in `realm`.
    pub fn cars_in(&self, realm: Realm) -> usize {
        self.realms.get(&realm).copied().unwrap_or(self.cars)
    }
}

/// The world a player's car or a traffic car is in. Players in an event's round drive in
/// one of its own (the server's), where they see only each other and the traffic there;
/// without one, a car is in the normal world (`Realm::NORMAL`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Realm(pub u32);

impl Realm {
    pub const NORMAL: Self = Self(0);

    /// The realm of something that may have one.
    pub fn of(realm: Option<&Realm>) -> Self {
        realm.copied().unwrap_or_default()
    }
}

/// The road network traffic drives on (`Network`, made at startup), and what each
/// chassis looks like as it leaves the factory (`FactoryLooks`).
pub struct NetworkPlugin;

impl Plugin for NetworkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_network)
            .init_resource::<FactoryLooks>();
    }
}

fn make_network(mut commands: Commands, terrain: Res<Terrain>) {
    commands.insert_resource(Network::new(&terrain));
}

/// The traffic's simulation (a server's): drivers, crashes, cars coming and going around
/// the players.
pub struct TrafficPlugin;

impl Plugin for TrafficPlugin {
    fn build(&self, app: &mut App) {
        // The repo's catalogue in the tests (the server's own is in before: `server_app`).
        #[cfg(test)]
        if !app.world().contains_resource::<Current>() {
            app.insert_resource(Current(crate::catalogue::builtin()));
        }
        if !app.is_plugin_added::<NetworkPlugin>() {
            app.add_plugins(NetworkPlugin);
        }
        app.init_resource::<Traffic>()
            .add_systems(
                Startup,
                (|mut commands: Commands, network: Res<Network>, terrain: Res<Terrain>| {
                    commands.insert_resource(Spawner::new(&network).with_fences(&terrain));
                })
                .after(make_network),
            )
            .init_resource::<CarNumbers>()
            .add_systems(Update, populate)
            .add_systems(Update, show.after(populate).before(crate::looks::show_cars))
            .add_systems(FixedUpdate, step.after(crate::sim::simulate));
    }
}

/// A car driven somewhere else (on the server, a player's): traffic keeps its distance
/// and crashes into it, but doesn't move it. Its body is where it is now.
#[derive(Component, Clone)]
pub struct Visitor {
    pub body: RigidBody,
    pub hull: Obb,
    /// Its horn sounds (traffic may answer: `horns`).
    pub horn: bool,
}

/// Numbers for the cars: one counter for the traffic and (on the server) the players'
/// cars, so a car's number doesn't tell which it is.
#[derive(Resource)]
pub struct CarNumbers(u32);

impl Default for CarNumbers {
    fn default() -> Self {
        Self(1)
    }
}

impl CarNumbers {
    /// A number no car had yet.
    pub fn take(&mut self) -> u32 {
        let number = self.0;
        self.0 = self.0.wrapping_add(1);
        number
    }
}

/// What each chassis looks like as it leaves the factory (with its base engine), made
/// when first needed.
#[derive(Resource, Default)]
pub struct FactoryLooks(u64, Vec<Option<Looks>>);

impl FactoryLooks {
    /// `catalogue`'s `chassis` as it leaves the factory, in `paint`.
    pub fn get(&mut self, catalogue: &Shared, chassis: usize, paint: usize) -> Looks {
        if self.1.is_empty() || self.0 != catalogue.fingerprint() {
            *self = Self(catalogue.fingerprint(), vec![None; catalogue.chassis.len()]);
        }
        let mut looks = self.1[chassis]
            .get_or_insert_with(|| Looks::of(&CarSetup::to_look_at(catalogue, chassis, 0)))
            .clone();
        looks.build.paint = paint;
        crate::items::paint_all(&mut looks.car, paint);
        looks
    }
}

/// Gives every traffic car the looks of its chassis (a lorry its rig), and shows how it
/// moves: where its centre of mass is (its `Transform`, as for any car with `Looks`), its
/// wheels rolling and steering on a suspension at rest, and its engine (`motion`).
#[allow(clippy::type_complexity)]
fn show(
    mut commands: Commands,
    catalogue: Res<Current>,
    mut factory: ResMut<FactoryLooks>,
    mut new: Query<(Entity, &TrafficCar, &mut Transform), (Without<Looks>, Without<Rig>)>,
    mut cars: Query<(&TrafficCar, &Looks, &mut Transform, &mut Motion)>,
    mut rigs: Query<(&TrafficCar, &Rig, &mut Transform, &mut Motion), Without<Looks>>,
) {
    for (entity, car, mut transform) in &mut new {
        if let Some(rig) = &car.rig {
            *transform = car.transform(rig.body_offset);
            commands
                .entity(entity)
                .insert((car.rig_motion(), rig.clone()));
            continue;
        }
        let looks = factory.get(&catalogue, car.chassis, car.paint);
        *transform = car.transform(looks.body_offset);
        commands.entity(entity).insert((car.motion(&looks), looks));
    }
    // Written only where they differ: a car standing (at a light, in a queue) changes
    // nothing, so its parts aren't posed again (see `visuals::pose_parts`).
    for (car, looks, mut transform, mut motion) in &mut cars {
        transform.set_if_neq(car.transform(looks.body_offset));
        motion.set_if_neq(car.motion(looks));
    }
    for (car, rig, mut transform, mut motion) in &mut rigs {
        transform.set_if_neq(car.transform(rig.body_offset));
        motion.set_if_neq(car.rig_motion());
    }
}

/// Someone traffic drives around (a player on the server): where they are is the
/// entity's `Transform`.
#[derive(Component)]
pub struct Anchor;

/// A traffic car.
#[derive(Component)]
pub struct TrafficCar {
    /// Its number (from `CarNumbers`), for the server to tell players which is which.
    pub id: u32,
    /// Whether it crashed.
    pub crashed: bool,
    /// What it looks like: its chassis and paint (in the catalogue), or the rig it is
    /// (a lorry, a tractor).
    pub chassis: usize,
    pub paint: usize,
    pub rig: Option<Rig>,
    kind: Kind,
    /// Its reference point is the body's design origin (on the ground midway between the
    /// axles); the centre of mass is above it.
    pub body: RigidBody,
    /// Its box in the body's frame, down to the ground (it stands on it once crashed).
    pub hull: Obb,
    wheels: Wheels,
    /// Whoever drives it, until it crashes.
    driver: Option<Driver>,
    /// A field tractor's work (`fields.rs`), until it's on the road (and drives) or
    /// crashes.
    work: Option<Box<fields::Work>>,
    /// How far the wheels have rolled (m), and the front wheels' steering angle (rad).
    rolled: f32,
    steer: f32,
    /// How long it's been still since it crashed (s).
    still: f32,
    /// Its route ended (a one-way road's dead end, at the map's edge) and it's there: it
    /// goes (`step` despawns it).
    gone: bool,
    /// Broken down on the motorway's hard shoulder (`breakdown.rs`): no driver, standing
    /// with its hazards on and its engine off, until it's knocked (a wreck then).
    broken: bool,
}

struct Driver {
    /// The legs ahead, the one it's on first.
    route: VecDeque<Leg>,
    /// Where the path starts on the first leg's lane: past the corner into it (m).
    start: f32,
    /// How far the front axle is along the path (m).
    along: f32,
    /// The rear axle, dragged after the front one.
    rear: Vec2,
    speed: f32,
    /// How it drives: as rolled (`rolled`), and as it drives now, for the road's
    /// conditions (`Temperament::within`, set every step).
    rolled: Temperament,
    temper: Temperament,
    rng: Rng,
    /// The way ahead along `route` from `start`, built again only when they change.
    path: Path,
    /// The gear it's in and what the engine does.
    shifter: Shifter,
    /// On the brakes (slowing harder than the engine does, or standing still and not
    /// pulling away): its brake lamps are lit.
    braking: bool,
    /// The left and right indicators for the junction ahead, once it's decided (coming up
    /// to it, `signal`) until through it.
    indicators: Option<[bool; 2]>,
    /// The narrow part ahead, once it's near (`approaching`) until the route goes in.
    narrow: Option<Approach>,
    /// Held before a level crossing the train is on or coming to (`railway.rs`): how far
    /// its front is from the line (m).
    train: Option<f32>,
    /// The junctions on the route ahead (`SEE`) and the one it's going through.
    crossings: Vec<JunctionAhead>,
    /// The junction ahead where it gives way, once it's near (`yielding`) until through.
    give: Option<Yielding>,
    /// Passing something (`overtaking`); how long it's followed something slow it might
    /// pass (s), and how long until it looks whether to pass again (s).
    overtake: Option<overtaking::Overtake>,
    behind: f32,
    rest: f32,
    /// How much more of the limit than its own share it goes: passing up to
    /// `overtaking::PASS_SHARE`, easing off after.
    boost: f32,
    /// Following something near (within the gap it wants and `QUEUED`) or held at a line:
    /// held up (nobody passes it alone).
    blocked: bool,
    /// The leg it came along before the route's first and the lane it took there
    /// (`choices`: on in a merge lane).
    came: Option<(Leg, LaneChoice)>,
    /// On a carriageway: its lane and the change it's making (`motorway.rs`).
    lanes: Option<motorway::Lanes>,
    /// On a slip road onto a carriageway (its merge lane, or where none is mapped its
    /// through lane), and how long it's stood waiting at the join there (s).
    joining: bool,
    join_waited: f32,
    /// Its horn (`horns`).
    honker: horns::Honker,
    /// Its hazard lights, braking hard at the tail of a slowdown on the motorway
    /// (`hazards`).
    hazards: hazards::Hazards,
    /// What it drives: a lorry keeps to the carriageways, a tractor off the motorway
    /// (`ways`); a tractor never honks (`Kind::honks`).
    kind: Kind,
}

/// What a traffic vehicle is: a catalogue car, or a rig of its own (`Rig`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Car,
    Lorry,
    Tractor,
}

impl Kind {
    /// Its driver honks and answers honks (by its temperament, `horns`): a car's and a
    /// lorry's (its air horn), a tractor's never.
    pub(super) fn honks(self) -> bool {
        self != Kind::Tractor
    }
}

/// A junction on a driver's route (`network::Network::junctions`): which, the way it
/// takes through it, its leg in and where that leg's lane ends along its path (m).
#[derive(Clone, Copy, Debug)]
struct JunctionAhead {
    junction: u32,
    turn: usize,
    entrance: Leg,
    entry: f32,
}

/// A driver coming up to a junction where it gives way (`give_way`): how far its front
/// bumper is from where it waits (m; less than 0 past it), whether it may go, whether it's
/// held (stopping there, as for a car standing there) and how long it's been held (s),
/// whether it stood still there (at a stop), and whether it goes without looking.
#[derive(Clone, Copy, Debug)]
struct Yielding {
    junction: u32,
    turn: usize,
    to_line: f32,
    go: bool,
    held: bool,
    waited: f32,
    stood: bool,
    blind: bool,
}

/// A driver coming up to a narrow part (`network::Narrows`): how far its waiting line is,
/// and whether it may go in (`admit`).
#[derive(Clone, Copy, Debug)]
struct Approach {
    part: u32,
    /// From which end (`network::Narrow::ends`).
    end: usize,
    /// How far the front bumper is from the waiting line (m; less than 0 past it).
    to_line: f32,
    /// Let in: it goes on in, and once past the line (`COMMITTED`) whatever happens.
    go: bool,
    /// Held: stopping at the line (as for a car standing there); since when it came, the
    /// time it's been held (s).
    held: bool,
    waited: f32,
}

/// A small xorshift generator: each driver has its own.
#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, (low, high): (f32, f32)) -> f32 {
        low + (high - low) * self.next()
    }

    /// An index into `weights`, picked in proportion to them.
    fn pick(&mut self, weights: impl Iterator<Item = f32> + Clone) -> usize {
        let total: f32 = weights.clone().sum();
        let mut x = self.next() * total;
        let mut last = 0;
        for (i, w) in weights.enumerate() {
            if x < w {
                return i;
            }
            x -= w;
            last = i;
        }
        last
    }
}

impl TrafficCar {
    /// A car of `chassis` and `paint` (in `catalogue`) with its front axle `s` along
    /// `leg`'s lane, driving off at a little under the limit.
    fn new(
        (catalogue, network, terrain): (&Shared, &Network, &Terrain),
        chassis: usize,
        paint: usize,
        leg: Leg,
        s: f32,
        temper: Temperament,
        seed: u64,
    ) -> Self {
        let mut car = Self::parked(catalogue, chassis, paint);
        // Someone drives it.
        let driver = crate::car::driver_place(&catalogue.chassis[chassis]);
        car.body.load(crate::car::DRIVER_MASS, driver);
        let shifter = Shifter::new(
            // Half the cars of a chassis with automatic trims are automatics (user's
            // decision), by a bit of the driver's seed.
            (seed >> 40 & 1 == 1)
                .then(|| Powertrain::automatic(catalogue, chassis))
                .flatten()
                .unwrap_or_else(|| Powertrain::factory(catalogue, chassis)),
            temper.eager,
        );
        car.drive_off((network, terrain), (leg, s), temper, (seed, shifter));
        car
    }

    /// Its driver sets off with its front axle `s` along `leg`'s lane at a little under
    /// the limit (on the motorway at its speed), shifting with `shifter` (driving what the
    /// car is, its `kind`).
    fn drive_off(
        &mut self,
        (network, terrain): (&Network, &Terrain),
        (leg, s): (Leg, f32),
        temper: Temperament,
        (seed, shifter): (u64, Shifter),
    ) {
        let car = self;
        let wheels = car.wheels;
        let mut driver = Driver {
            route: VecDeque::from([leg]),
            start: s,
            along: 0.0,
            rear: Vec2::ZERO,
            speed: 0.0,
            rolled: temper,
            temper,
            rng: Rng(seed | 1),
            path: Path::default(),
            braking: false,
            indicators: None,
            narrow: None,
            train: None,
            crossings: Vec::new(),
            give: None,
            overtake: None,
            behind: 0.0,
            rest: 0.0,
            boost: 0.0,
            blocked: false,
            came: None,
            lanes: None,
            joining: false,
            join_waited: 0.0,
            honker: horns::Honker::new(seed),
            hazards: hazards::Hazards::default(),
            shifter,
            kind: car.kind,
        };
        driver.plan(network);
        let path = &mut driver.path;
        path.build(network, &driver.route, driver.start, None);
        // Starting at a little under the lowest limit just ahead.
        let lowest = (path.at.iter().zip(&path.limits))
            .take_while(|&(&at, _)| at < 150.0)
            .map(|(_, &limit)| limit)
            .fold(f32::INFINITY, f32::min);
        // On the motorway at the speed it likes (it's in a stream there).
        let share = if network.edges[leg.edge as usize].carriageway {
            1.0
        } else {
            0.8
        };
        driver.speed = (share * temper.speed * lowest).min(temper.top);
        // On a slip road no faster than its bends ahead let it, and able to stop at a
        // join with no merge lane, where it may have to give way (`motorway::join`).
        if path::slip(network, leg) {
            let bends = (path.at.iter().zip(&path.bends))
                .take_while(|&(&at, _)| at < 150.0)
                .map(|(_, &bend)| temper.bend(bend))
                .fold(f32::INFINITY, f32::min);
            driver.speed = driver.speed.min(bends);
            if let Some((_, line)) = motorway::bare_join(network, &driver.route, path) {
                let overhang = car.hull.half.z - wheels.wheelbase / 2.0;
                let room = (line - overhang).max(0.0);
                driver.speed = driver.speed.min((2.0 * temper.braking * room).sqrt());
            }
        }
        driver.shifter.cruise(driver.speed);
        let (front, direction) = path.point(0.0);
        driver.rear = front - direction * wheels.wheelbase;
        // On a bridge's deck, or under any.
        car.body.position.y = if network.edges[leg.edge as usize].bridge {
            f32::INFINITY
        } else {
            f32::NEG_INFINITY
        };
        car.place(terrain, front, driver.rear, driver.speed, 0.0);
        car.driver = Some(driver);
    }

    /// A car of `chassis` and `paint` (in `catalogue`) without a driver, at the origin.
    fn parked(catalogue: &Shared, chassis: usize, paint: usize) -> Self {
        let model = &catalogue.chassis[chassis];
        let wheels = model.wheels();
        let mut hull = body_box(model, model.track, &model.wheels);
        let top = hull.center.y + hull.half.y;
        hull.center.y = top / 2.0;
        hull.half.y = top / 2.0;
        let mass = crate::car::factory_mass(catalogue, chassis);
        let size = Vec3::new(model.body.width, 1.0, model.body.length);
        let mut body = RigidBody::new(
            Vec3::ZERO,
            Quat::IDENTITY,
            mass,
            RigidBody::box_inertia(mass, size),
        );
        body.center = Vec3::new(0.0, model.cg_height, 0.0);
        Self {
            id: 0,
            crashed: false,
            chassis,
            paint,
            rig: None,
            kind: Kind::Car,
            body,
            hull,
            wheels,
            driver: None,
            work: None,
            rolled: 0.0,
            steer: 0.0,
            still: 0.0,
            gone: false,
            broken: false,
        }
    }

    /// Where its centre of mass is, for a car whose design frame is `body_offset` from it
    /// (its `Looks`' or `Rig`'s): its `Transform`.
    pub fn transform(&self, body_offset: Vec3) -> Transform {
        let rotation = self.body.rotation;
        Transform::from_translation(self.body.position - rotation * body_offset)
            .with_rotation(rotation)
    }

    /// What moves on it, for a car that `looks` so: the wheels roll and the front ones
    /// steer, on a suspension at rest; the engine as the driver drives it (idling once
    /// crashed).
    pub fn motion(&self, looks: &Looks) -> Motion {
        let axle = |i: usize| {
            (
                looks.axles[i].geometry.design_angle(),
                looks.axles[i].radius,
            )
        };
        self.motion_with([axle(0), axle(1)], || {
            powertrain::idling(&looks.build.catalogue, self.chassis)
        })
    }

    /// What moves on a rig (a lorry, a tractor) as `motion` says for a car: its steered
    /// axle's wheels as the front ones, the others as the rear ones.
    pub fn rig_motion(&self) -> Motion {
        let radius = |steered: bool| {
            (self.rig.iter().flat_map(|rig| &rig.axles))
                .find(|a| a.steered == steered)
                .map_or(1.0, |a| a.radius)
        };
        let kind = self.kind;
        self.motion_with([(0.0, radius(true)), (0.0, radius(false))], || match kind {
            Kind::Tractor => tractor::idling(),
            _ => lorry::idling(),
        })
    }

    /// What moves on it, the front and rear axles' arm angles at rest and tire radii as
    /// `axles` says, its engine idling as `idling` says once crashed.
    fn motion_with(
        &self,
        axles: [(f32, f32); 2],
        idling: impl FnOnce() -> crate::audio::EngineRun,
    ) -> Motion {
        Motion {
            wheels: std::array::from_fn(|corner| {
                let (theta, radius) = axles[corner / 2];
                WheelMotion {
                    theta,
                    steer: if corner < 2 { self.steer } else { 0.0 },
                    spin: self.rolled / radius,
                    flat: false,
                }
            }),
            engine: match (&self.driver, &self.work) {
                (Some(d), _) => d.shifter.run(),
                (None, Some(work)) => work.shifter.run(),
                (None, None) if self.broken => crate::audio::EngineRun::default(),
                (None, None) => idling(),
            },
            // Only one backing out of a pass gone wrong reverses (`backing`). A wreck's
            // hazards blink until it goes, a broken-down car's while it stands, a driver's
            // at the tail of a slowdown on the motorway (`hazards`). A field tractor
            // signals left on its way out onto the road.
            lamps: Lamps {
                braking: self.driver.as_ref().is_some_and(|d| d.braking)
                    || self.work.as_ref().is_some_and(|w| w.braking),
                reversing: (self.driver.as_ref())
                    .is_some_and(|d| d.overtake.is_some_and(|o| o.backing.is_some())),
                indicators: self.signals(),
                horn: self.driver.as_ref().is_some_and(|d| d.honker.honking()),
            },
        }
    }

    /// How fast its centre of mass moves, for a car whose design frame is `body_offset`
    /// from it.
    pub fn center_velocity(&self, body_offset: Vec3) -> Vec3 {
        let body = &self.body;
        let arm = -(body.rotation * body_offset);
        body.velocity + body.angular_velocity.cross(arm)
    }

    /// Sets the body on the ground under its axles, moving at `speed` and turning at
    /// `yaw_rate`.
    fn place(&mut self, terrain: &Terrain, front: Vec2, rear: Vec2, speed: f32, yaw_rate: f32) {
        let forward = (front - rear).normalize_or(Vec2::NEG_Y);
        let right = Vec2::new(-forward.y, forward.x);
        let middle = (front + rear) / 2.0;
        // On the level the car is on (from the last step, or where it was spawned).
        let level = self.body.position.y;
        let height = |p: Vec2| terrain.ground(p.x, p.y, level).height;
        let track = (self.wheels.track[0] + self.wheels.track[1]) / 2.0;
        let (hf, hr) = (height(front), height(rear));
        let (hl, hrt) = (
            height(middle - right * track / 2.0),
            height(middle + right * track / 2.0),
        );
        let ahead = Vec3::new(
            forward.x * self.wheels.wheelbase,
            hf - hr,
            forward.y * self.wheels.wheelbase,
        )
        .normalize();
        let side = Vec3::new(right.x * track, hrt - hl, right.y * track).normalize();
        let up = side.cross(ahead).normalize();
        let side = ahead.cross(up);
        self.body.rotation = Quat::from_mat3(&Mat3::from_cols(side, up, -ahead));
        self.body.position = Vec3::new(middle.x, (hf + hr) / 2.0, middle.y);
        self.body.velocity = ahead * speed;
        self.body.angular_velocity = up * yaw_rate;
    }

    /// The box where the car is now.
    /// The left and the right indicators it has on (both: the hazard lights).
    pub fn signals(&self) -> [bool; 2] {
        match &self.driver {
            Some(driver) if driver.hazards.on() => Lamps::HAZARDS,
            Some(driver) => (driver.overtake.and_then(|o| o.indicators()))
                .or(driver.lanes.and_then(|l| l.indicators()))
                .or(driver.indicators)
                .unwrap_or_default(),
            None if self.crashed || self.broken => Lamps::HAZARDS,
            None if self.work.as_ref().is_some_and(|w| w.leaving()) => [true, false],
            None => [false; 2],
        }
    }

    fn placed_hull(&self) -> Obb {
        self.hull.placed(self.body.position, self.body.rotation)
    }
}

/// What's on the road, for drivers to keep their distance to: where, how fast, and
/// how long and wide (half, m).
struct Vehicle {
    at: Vec2,
    /// How high it stands (its box's underside, m).
    height: f32,
    velocity: Vec2,
    /// Which way it points (unit).
    forward: Vec2,
    half_length: f32,
    half_width: f32,
    realm: Realm,
    /// A traffic driver held up in a queue (`Driver::blocked`), or passing something.
    queued: bool,
    passing: bool,
    /// A traffic car (not a player's), one merging onto the motorway, and how far left it
    /// still moves changing lanes there (m; to the right, less than 0).
    traffic: bool,
    merging: bool,
    changing: f32,
    /// A car broken down on the motorway's hard shoulder (`breakdown.rs`).
    broken: bool,
}

impl Vehicle {
    fn of(body: &RigidBody, hull: &Obb, realm: Option<&Realm>) -> Self {
        Self {
            queued: false,
            passing: false,
            traffic: false,
            merging: false,
            changing: 0.0,
            broken: false,
            realm: Realm::of(realm),
            at: body.position.xz(),
            height: body.position.y + (body.rotation * hull.center).y - hull.half.y,
            velocity: body.velocity.xz(),
            forward: (body.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y),
            half_length: hull.half.z,
            half_width: hull.half.x,
        }
    }

    /// Whether it's on the road that's `height` high where it is (m), not on another level:
    /// on a bridge over it or under one. Every look at others on the road goes by this,
    /// with the height the road looked along has where the other one is (`Path::height`,
    /// `Network::height`), never the looker's own height: up or down a hill the car ahead
    /// is on its road however far off.
    fn on(&self, height: f32) -> bool {
        (self.height - height).abs() < LEVEL
    }

    /// Whether it may come to a place `height` high at `point` by a road unknown (a
    /// player's car heading for a junction): not from another level near there.
    fn may_reach(&self, point: Vec2, height: f32) -> bool {
        (self.height - height).abs() < LEVEL + STEEPEST * self.at.distance(point)
    }
}

impl TrafficCar {
    /// What's on the road for others: where it is, and whether its driver is held up or
    /// passing.
    fn vehicle(&self, realm: Option<&Realm>) -> Vehicle {
        let mut vehicle = Vehicle::of(&self.body, &self.hull, realm);
        vehicle.traffic = true;
        vehicle.broken = self.broken;
        if let Some(driver) = &self.driver {
            vehicle.queued = driver.blocked;
            vehicle.passing = driver.overtake.is_some();
            vehicle.merging = driver.joining || driver.lanes.is_some_and(|l| l.merging);
            vehicle.changing =
                (driver.lanes).map_or(0.0, |l| l.still_to_move(driver.path.beside(driver.along).0));
        }
        vehicle
    }
}

impl TrafficCar {
    /// Its driver drives for `road` from now on (its realm's weather).
    fn meet(&mut self, road: Road) {
        if let Some(driver) = self.driver.as_mut() {
            driver.temper = driver.rolled.within(road);
        }
    }
}

/// The conditions in `realm` at the server's time `now` (dry without the server's
/// `Daytime`), each realm's worked out once a step (`known`).
fn road_in(
    realm: Realm,
    (daytime, realms): (
        Option<&crate::net::daytime::Daytime>,
        Option<&crate::weather::Realms>,
    ),
    now: f64,
    known: &mut Vec<(Realm, Road)>,
) -> Road {
    if let Some(&(_, road)) = known.iter().find(|(r, _)| *r == realm) {
        return road;
    }
    let road = daytime.map_or(Road::DRY, |daytime| {
        let world = daytime.weather;
        let timeline = realms.map_or(world, |realms| realms.in_realm(realm, world));
        Road::of(&timeline, daytime.clock.game_seconds(now))
    });
    known.push((realm, road));
    road
}

/// Moves every traffic car on: drivers along their routes, crashed cars as loose bodies;
/// then the cars that touch each other or a player's crash (each realm on its own).
#[allow(clippy::type_complexity)]
fn step(
    mut commands: Commands,
    (time, real, fixed): (Res<Time>, Res<Time<Real>>, Res<Time<Fixed>>),
    (terrain, network, daytime, railway): (
        Res<Terrain>,
        Res<Network>,
        Option<Res<crate::net::daytime::Daytime>>,
        Option<Res<crate::rail::Railway>>,
    ),
    mut traffic: Query<(Entity, &mut TrafficCar, Option<&Realm>)>,
    visitors: Query<(Entity, &Visitor, Option<&Realm>)>,
    (mut honked, weather, mut roads): (
        Local<std::collections::HashSet<Entity>>,
        Option<Res<crate::weather::Realms>>,
        Local<Vec<(Realm, Road)>>,
    ),
    #[cfg(any(test, server))] load: Option<ResMut<crate::net::server::Load>>,
) {
    #[cfg(any(test, server))]
    let started = std::time::Instant::now();
    let dt = time.delta_secs();
    // Each driver drives for its realm's weather.
    let now = crate::net::stamp(&real, &fixed);
    roads.clear();
    let weathers = (daytime.as_deref(), weather.as_deref());
    for (_, mut car, realm) in &mut traffic {
        if car.driver.is_some() {
            let road = road_in(Realm::of(realm), weathers, now, &mut roads);
            car.meet(road);
        }
    }
    let vehicles: Vec<Vehicle> = (traffic.iter())
        .map(|(_, car, realm)| car.vehicle(realm))
        .chain((visitors.iter()).map(|(_, v, realm)| Vehicle::of(&v.body, &v.hull, realm)))
        .collect();
    // Who goes into the narrow parts ahead.
    {
        let mut cars: Vec<_> = traffic.iter_mut().collect();
        let mut cars: Vec<(&mut TrafficCar, Realm)> = (cars.iter_mut())
            .map(|(_, car, realm)| (&mut **car, Realm::of(*realm)))
            .collect();
        admit(&network, &mut cars, &vehicles, dt);
        // The traffic lights go by the clock the cars' states are stamped on.
        give_way(&network, &mut cars, &vehicles, now, dt);
    }
    // The trains (by the server's clock, as the players have them) and the level
    // crossings closed for them, which drivers wait at (`railway.rs`).
    let (trains, closed) = match (daytime.as_deref(), railway.as_deref()) {
        (Some(daytime), Some(railway)) => (
            railway.trains(&terrain, &daytime.clock, now),
            railway.closed(&terrain, &daytime.clock, now),
        ),
        _ => (Vec::new(), Vec::new()),
    };
    let mut contacts = Vec::new();
    for (i, (entity, mut car, _)) in traffic.iter_mut().enumerate() {
        let overhang = vehicles[i].half_length - car.wheels.wheelbase / 2.0;
        if let Some(driver) = car.driver.as_mut() {
            driver.train = driver.held_by_train(overhang, &closed);
        }
        if car.driver.is_some() {
            drive(&mut car, i, &vehicles, &network, &terrain, dt);
        } else if car.work.is_some() {
            fields::work(&mut car, i, &vehicles, &network, &terrain, dt);
        } else if !car.gone && !car.broken {
            tumble(&mut car, &terrain, &mut contacts, dt);
        }
        if car.gone {
            commands.entity(entity).despawn();
        }
    }
    // Honks begun this step, traffic's (not answers) and players', answered.
    {
        let mut honks = Vec::new();
        let mut listeners = Vec::new();
        for (_, car, realm) in &mut traffic {
            let at = car.body.position.xz();
            let car = car.into_inner();
            if let Some(driver) = car.driver.as_mut().filter(|d| d.kind.honks()) {
                if driver.honker.started && !driver.honker.answer {
                    honks.push((at, Realm::of(realm), Some(listeners.len())));
                }
                listeners.push(horns::Listener {
                    at,
                    realm: Realm::of(realm),
                    honker: &mut driver.honker,
                    temper: driver.temper,
                });
            }
        }
        let mut still = std::collections::HashSet::new();
        for (entity, visitor, realm) in &visitors {
            if visitor.horn {
                still.insert(entity);
                if !honked.contains(&entity) {
                    honks.push((visitor.body.position.xz(), Realm::of(realm), None));
                }
            }
        }
        *honked = still;
        horns::answer(&honks, &mut listeners);
    }

    // Knocks between traffic cars: each car's box placed once, and again only where a
    // knock moved it. (In the query's order, pairs as `iter_combinations_mut` gives them.)
    let mut cars: Vec<(Mut<TrafficCar>, Realm)> = (traffic.iter_mut())
        .map(|(_, car, realm)| (car, Realm::of(realm)))
        .collect();
    let mut hulls: Vec<Obb> = cars.iter().map(|(car, _)| car.placed_hull()).collect();
    for i in 0..cars.len() {
        let (before, after) = cars.split_at_mut(i + 1);
        let (a, ra) = &mut before[i];
        for (j, (b, rb)) in (i + 1..).zip(after) {
            if ra != rb || a.gone || b.gone {
                continue;
            }
            if let Some(contact) = hulls[i].contact(&hulls[j]) {
                collide(a, b, &contact, dt);
                hulls[i] = a.placed_hull();
                hulls[j] = b.placed_hull();
            }
        }
    }
    // Players' cars: only the traffic car is moved (the player's is pushed off on its own
    // side).
    for (_, visitor, realm) in &visitors {
        let hull = visitor
            .hull
            .placed(visitor.body.position, visitor.body.rotation);
        for ((car, r), placed) in cars.iter_mut().zip(&mut hulls) {
            if *r != Realm::of(realm) || car.gone {
                continue;
            }
            if let Some(contact) = placed.contact(&hull) {
                // (Any knock crashes a traffic car.)
                let mut other = visitor.body.clone();
                collision::resolve(&mut car.body, Some(&mut other), &[contact], OBSTACLE, dt);
                crash(car);
                *placed = car.placed_hull();
            }
        }
    }
    // The trains: only the traffic car is moved (and crashes), as by a player's car.
    let train_hull = crate::rail::Train::hull();
    for train in &trains {
        let hull = train_hull.placed(train.body.position, train.body.rotation);
        for ((car, _), placed) in cars.iter_mut().zip(&mut hulls) {
            if car.gone {
                continue;
            }
            if let Some(contact) = placed.contact(&hull) {
                let mut other = train.body.clone();
                collision::resolve(&mut car.body, Some(&mut other), &[contact], OBSTACLE, dt);
                crash(car);
                *placed = car.placed_hull();
            }
        }
    }
    drop(cars);
    #[cfg(any(test, server))]
    if let Some(mut load) = load {
        let (spent, cars) = (started.elapsed(), traffic.iter().count() as u32);
        load.add(|costs| {
            costs.traffic += spent;
            costs.traffic_steps += cars;
        });
    }
}

/// The driver's done: the car is a loose body from now on (and awake).
fn crash(car: &mut TrafficCar) {
    car.driver = None;
    car.work = None;
    car.broken = false;
    car.crashed = true;
    car.still = 0.0;
}

/// Two traffic cars touch: both crash. (Wrecks lying against each other already have: they
/// settle, `tumble`, unless the knock moves them.)
fn collide(a: &mut TrafficCar, b: &mut TrafficCar, contact: &Contact, dt: f32) {
    if !(a.crashed && b.crashed) {
        crash(a);
        crash(b);
    }
    collision::resolve(&mut a.body, Some(&mut b.body), &[*contact], OBSTACLE, dt);
}

/// A crashed car: a loose body on its box, against the ground, houses and trees.
fn tumble(car: &mut TrafficCar, terrain: &Terrain, contacts: &mut Vec<Contact>, dt: f32) {
    let body = &mut car.body;
    if body.velocity.length() < STILL && body.angular_velocity.length() < STILL {
        car.still += dt;
        if car.still > SETTLE_TIME {
            body.velocity = Vec3::ZERO;
            body.angular_velocity = Vec3::ZERO;
            return;
        }
    } else {
        car.still = 0.0;
    }
    body.add_force_at_center(GRAVITY * body.mass);
    body.integrate_velocity(dt);
    let hull = car.hull.placed(body.position, body.rotation);
    contacts.clear();
    collision::ground_contacts(&hull, |p| terrain.ground_under(p), contacts);
    collision::resolve(body, None, contacts, GROUND, dt);
    contacts.clear();
    terrain.obstacles.contacts(&hull, contacts);
    collision::resolve(body, None, contacts, OBSTACLE, dt);
    // (A wreck has no wheels to land on: once hit hard, its spin stays held.)
    collision::hold_spin(body);
    body.integrate_position(dt);
    let forward = body.rotation * Vec3::NEG_Z;
    car.rolled += body.velocity.dot(forward) * dt;
}

/// The rigs' looks by name (their models'), for the models' and the wire's tests.
#[cfg(test)]
pub(crate) fn rigs() -> Vec<(&'static str, Rig)> {
    vec![
        ("lorry", lorry::a_rig()),
        ("tractor", tractor::a_rig(false)),
        ("tractor_cultivator", tractor::a_rig(true)),
    ]
}

/// The lorry's rig.
#[cfg(test)]
pub(crate) fn a_rig() -> Rig {
    lorry::a_rig()
}

#[cfg(test)]
pub(crate) mod bench;
#[cfg(test)]
mod tests;
