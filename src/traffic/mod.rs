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
//! and go out of sight around the players: every `Anchor` (the server's players).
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
//! (`motorway.rs`).
//! `TrafficPlugin` is the simulation, which only a server has (alone too: the game's own,
//! `net::local`); a player gets its cars like any other car the server sends.
//! `NetworkPlugin` is the road network, which players use too. Each car also has the `Looks` and `Motion` of its chassis as it
//! leaves the factory (`show`), so it's drawn (and sent to players) like any other car.

mod horns;
pub mod junctions;
pub mod lights;
mod motorway;
pub mod network;
mod overtaking;
mod powertrain;

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;

use crate::body::Wheels;
use crate::car::{CarSetup, body_box};
use crate::catalogue::{Current, Shared};
use crate::looks::{Lamps, Looks, Motion, WheelMotion};
use crate::physics::GRAVITY;
use crate::physics::collision::{self, Contact, GROUND, OBSTACLE, Obb};
use crate::physics::rigid_body::RigidBody;
use crate::terrain::Terrain;
use network::{Across, AtLine, LaneChoice, Leg, Network};
use powertrain::{Powertrain, Shifter};

/// How many traffic cars there are around the player by default.
pub const DEFAULT_CARS: usize = 20;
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
/// Where cars may appear: a spot every so far along the roads (m).
const SPAWN_STEP: f32 = 30.0;

/// How far ahead a driver plans the route and looks for bends and limits, and for cars
/// to follow (m).
const LOOKAHEAD: f32 = 200.0;
const FOLLOW_RANGE: f32 = 100.0;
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
/// On the motorway's carriageways over this far (m): their lines are long straights
/// with kinks of a degree or two at the map's points, gentle bends a short chord would
/// take for sharp ones.
const LONG_CHORD: f32 = 25.0;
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
const AGGRESSIVE_EAGER: f32 = 1.6;
/// Changing lanes on the motorway (MOBIL, `motorway.rs`): calm to keen drivers'
/// politeness is 0.5 to 0.3, the braking they let the car they move in front of need at
/// most 2 to 3 m/s², their threshold 0.2 to 0.1 m/s², moving over takes 4 to 3.5 s; all
/// keep right by this (m/s², Kesting's 0.3). Aggressive ones: hardly polite, braking 3 to
/// 6 m/s² (the less careful, the more), little threshold, keeping right less, quick over.
const KEEP_RIGHT: f32 = 0.3;
const AGGRESSIVE_POLITENESS: f32 = 0.05;
const AGGRESSIVE_THRESHOLD: f32 = 0.05;
const AGGRESSIVE_KEEP: f32 = 0.2;
const AGGRESSIVE_CHANGE: f32 = 2.5;
/// Merging onto the motorway drivers speed up this hard at least (m/s², the intelligent
/// driver model's), with all the engine (`Shifter::floored`).
const MERGE_ACCELERATION: f32 = 2.5;
/// The share of traffic cars painted at a paint shop (the rest in their factory paint).
const PAINTED: f32 = 0.2;
/// Masses of an engine and gearbox, added to a chassis' (kg).
const DRIVETRAIN_MASS: f32 = 230.0;
/// A crashed car stops being simulated once it's been this still for this long (m/s,
/// rad/s, s).
const STILL: f32 = 0.05;
const SETTLE_TIME: f32 = 2.0;

/// How many traffic cars drive around each player (the server's `--traffic`), and in
/// the realms that want another number (e.g. none in an event's round without traffic).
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
    /// How many cars drive around each player in `realm`.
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
        // The built-in catalogue, unless the server was given another.
        #[cfg(not(target_arch = "wasm32"))]
        if !app.world().contains_resource::<Current>() {
            app.insert_resource(Current(crate::catalogue::builtin()));
        }
        if !app.is_plugin_added::<NetworkPlugin>() {
            app.add_plugins(NetworkPlugin);
        }
        app.init_resource::<Traffic>()
            .add_systems(
                Startup,
                (|mut commands: Commands, network: Res<Network>| {
                    commands.insert_resource(Spawner::new(&network));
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

/// Gives every traffic car the looks of its chassis, and shows how it moves: where its
/// centre of mass is (its `Transform`, as for any car with `Looks`), its wheels rolling
/// and steering on a suspension at rest, and its engine idling.
fn show(
    mut commands: Commands,
    catalogue: Res<Current>,
    mut factory: ResMut<FactoryLooks>,
    mut new: Query<(Entity, &TrafficCar, &mut Transform), Without<Looks>>,
    mut cars: Query<(&TrafficCar, &Looks, &mut Transform, &mut Motion)>,
) {
    for (entity, car, mut transform) in &mut new {
        let looks = factory.get(&catalogue, car.chassis, car.paint);
        *transform = car.transform(&looks);
        commands.entity(entity).insert((car.motion(&looks), looks));
    }
    for (car, looks, mut transform, mut motion) in &mut cars {
        *transform = car.transform(looks);
        *motion = car.motion(looks);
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
    /// What it looks like: its chassis and paint (in the catalogue).
    pub chassis: usize,
    pub paint: usize,
    /// Its reference point is the body's design origin (on the ground midway between the
    /// axles); the centre of mass is above it.
    pub body: RigidBody,
    /// Its box in the body's frame, down to the ground (it stands on it once crashed).
    pub hull: Obb,
    wheels: Wheels,
    /// Whoever drives it, until it crashes.
    driver: Option<Driver>,
    /// How far the wheels have rolled (m), and the front wheels' steering angle (rad).
    rolled: f32,
    steer: f32,
    /// How long it's been still since it crashed (s).
    still: f32,
    /// Its route ended (a one-way road's dead end, at the map's edge) and it's there: it
    /// goes (`step` despawns it).
    gone: bool,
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
    /// How it drives.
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
    /// The junctions on the route ahead (`SEE`) and the one it's going through.
    crossings: Vec<JunctionAhead>,
    /// The junction ahead where it gives way, once it's near (`yielding`) until through.
    give: Option<Yielding>,
    /// Passing something (`overtaking`); how long it's followed something slow it might
    /// pass (s), and how long until it looks whether to pass again (s).
    overtake: Option<overtaking::Overtake>,
    behind: f32,
    rest: f32,
    /// Following something near (within the gap it wants and `QUEUED`) or held at a line:
    /// held up (nobody passes it alone).
    blocked: bool,
    /// The leg it came along before the route's first and the lane it took there
    /// (`choices`: on in a merge lane).
    came: Option<(Leg, LaneChoice)>,
    /// On a carriageway: its lane and the change it's making (`motorway.rs`).
    lanes: Option<motorway::Lanes>,
    /// On a slip road onto a carriageway's merge lane.
    joining: bool,
    /// Its horn (`horns`).
    honker: horns::Honker,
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

/// How a driver drives (user's decision: from calm to keen, and some aggressive ones,
/// `AGGRESSIVE`): rolled when it appears (`Temperament::roll`).
#[derive(Clone, Copy, Debug)]
struct Temperament {
    /// The share of the limit it likes to go.
    speed: f32,
    /// The intelligent driver model's time gap (s), acceleration and comfortable braking
    /// (m/s²), and how hard it takes bends (sideways, m/s²).
    time_gap: f32,
    acceleration: f32,
    braking: f32,
    cornering: f32,
    /// How eagerly it shifts (`Shifter`: 0 the calmest, 1 the keenest, more aggressive).
    eager: f32,
    /// Giving way at a junction: how long before someone with priority reaches where
    /// their ways meet it must be through there (s), and the chance it goes without
    /// looking.
    gap: f32,
    blind: f32,
    /// Overtaking: a leader slower than it would go by this share (one standing or
    /// crawling: any), followed this long (s); how much time it wants to spare before
    /// anyone coming would reach it once back in its lane (s; aggressive ones may shave
    /// it below what's safe).
    slower: f32,
    patience: f32,
    care: f32,
    /// Changing lanes on the motorway (`motorway.rs`, MOBIL): how much what others lose or
    /// gain counts against what it gains (0 to 1), how hard it lets the car it moves in
    /// front of brake at most (m/s²), how much it must gain to change (m/s²), how much
    /// more to move left than right (m/s², keeping right), and how long moving over
    /// takes (s).
    politeness: f32,
    safe: f32,
    threshold: f32,
    keep: f32,
    change: f32,
    /// Aggressive (they honk the most: `horns::chance`).
    aggressive: bool,
}

impl Temperament {
    /// A driver from the calmest to the keenest, liking to go `speed` × the limit
    /// (`KEEN`): all with the same intelligent driver model, the keener shifting later
    /// and taking shorter gaps.
    fn keen(speed: f32) -> Self {
        let k = ((speed - KEEN.0) / (KEEN.1 - KEEN.0)).clamp(0.0, 1.0);
        Self {
            speed,
            time_gap: TIME_GAP,
            acceleration: ACCELERATION,
            braking: COMFORT_BRAKING,
            cornering: CORNERING,
            eager: k,
            gap: 1.5 - 0.5 * k,
            blind: 0.0,
            slower: 0.25 - 0.1 * k,
            patience: 8.0 - 4.0 * k,
            care: 3.0 - 1.5 * k,
            politeness: 0.5 - 0.2 * k,
            safe: 2.0 + k,
            threshold: 0.2 - 0.1 * k,
            keep: KEEP_RIGHT,
            change: 4.0 - 0.5 * k,
            aggressive: false,
        }
    }

    /// An aggressive driver: faster than the limit, closer, quicker, harder in bends;
    /// `t` (0 to 1) from the mildest to the wildest, `care` its margin overtaking (s).
    fn aggressive(t: f32, care: f32) -> Self {
        let lerp = |(a, b): (f32, f32)| a + (b - a) * t;
        Self {
            speed: lerp(AGGRESSIVE_SPEED),
            time_gap: AGGRESSIVE_GAP,
            acceleration: AGGRESSIVE_ACCELERATION,
            braking: AGGRESSIVE_BRAKING,
            cornering: lerp(AGGRESSIVE_CORNERING),
            eager: AGGRESSIVE_EAGER,
            gap: 0.5,
            blind: 0.15,
            slower: 0.08,
            patience: 2.0,
            care,
            politeness: AGGRESSIVE_POLITENESS,
            // Those that misjudge passing misjudge cutting in too.
            safe: 4.5 - 1.5 * care,
            threshold: AGGRESSIVE_THRESHOLD,
            keep: AGGRESSIVE_KEEP,
            change: AGGRESSIVE_CHANGE,
            aggressive: true,
        }
    }

    /// A driver's temperament, at random: aggressive with the chance `AGGRESSIVE`.
    fn roll(rng: &mut Rng) -> Self {
        if rng.next() < AGGRESSIVE {
            let t = rng.next();
            Self::aggressive(t, rng.range((-1.0, 1.0)))
        } else {
            Self::keen(rng.range(KEEN))
        }
    }

    /// How fast it takes a bend that `bend` (m/s, at `CORNERING`) allows.
    fn bend(&self, bend: f32) -> f32 {
        bend * (self.cornering / CORNERING).sqrt()
    }

    /// The gap it wants to something ahead going `speed` while it goes `v` (m), as the
    /// intelligent driver model has it.
    fn wanted_gap(&self, v: f32, speed: f32) -> f32 {
        STANDSTILL_GAP
            + (v * self.time_gap
                + v * (v - speed) / (2.0 * (self.acceleration * self.braking).sqrt()))
            .max(0.0)
    }
}

/// The way ahead of a driver, along the lanes of its route with the corners at the
/// junctions rounded: points, their distance from the start, and the limit at each.
#[derive(Default)]
struct Path {
    points: Vec<Vec2>,
    at: Vec<f32>,
    limits: Vec<f32>,
    /// The speed the bend at each point allows (m/s).
    bends: Vec<f32>,
    /// Where the second leg begins (past the corner into it), if there's one, and where
    /// the corner out of it begins (or the path ends).
    seam: Option<f32>,
    after: f32,
    /// Where each leg's lane begins on it, and how far along the lane that is (m).
    legs: Vec<(f32, f32)>,
    /// The lane it takes in each leg (`choices`).
    choices: Vec<LaneChoice>,
    /// On a carriageway, the lanes beside the through lane at each point, and how far
    /// left of the through lane the path is (m: its merge or exit lane's path, or 0).
    beside: Vec<Across>,
    own: Vec<f32>,
}

impl Path {
    fn clear(&mut self) {
        self.points.clear();
        self.at.clear();
        self.limits.clear();
        self.bends.clear();
        self.legs.clear();
        self.choices.clear();
        self.beside.clear();
        self.own.clear();
        self.seam = None;
    }

    fn push(&mut self, p: Vec2, limit: f32, (beside, own): (Across, f32)) {
        if let Some(&last) = self.points.last() {
            let step = last.distance(p);
            if step < 1e-3 {
                return;
            }
            self.at.push(self.at.last().unwrap() + step);
        } else {
            self.at.push(0.0);
        }
        self.points.push(p);
        self.limits.push(limit);
        self.beside.push(beside);
        self.own.push(own);
    }

    /// The lanes beside the path and where the path is among them (`beside`, `own`) `d`
    /// along it.
    fn beside(&self, d: f32) -> (Across, f32) {
        let n = self.points.len();
        if n < 2 {
            return (self.beside.first().copied().unwrap_or_default(), 0.0);
        }
        let i = self.at.partition_point(|&a| a <= d).clamp(1, n - 1) - 1;
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((d - self.at[i]) / span).clamp(0.0, 1.0);
        (
            self.beside[i].lerp(&self.beside[i + 1], t),
            self.own[i] + (self.own[i + 1] - self.own[i]) * t,
        )
    }

    fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// How far along the path the point `s` along the lane of the route's leg `k` is (into
    /// the corner before it where that's before its start).
    fn at_lane(&self, k: usize, s: f32) -> f32 {
        let (at, from) = self.legs[k];
        at + s - from
    }

    /// The point `d` along the path (clamped to it), and the direction there.
    fn point(&self, d: f32) -> (Vec2, Vec2) {
        let n = self.points.len();
        if n < 2 {
            return (self.points.first().copied().unwrap_or(Vec2::ZERO), Vec2::Y);
        }
        let i = self.at.partition_point(|&a| a <= d).clamp(1, n - 1) - 1;
        let (a, b) = (self.points[i], self.points[i + 1]);
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((d - self.at[i]) / span).clamp(0.0, 1.0);
        let direction = (b - a).normalize_or(Vec2::Y);
        // Beyond the ends, straight on.
        let beyond = if d < 0.0 {
            d
        } else {
            (d - self.length()).max(0.0)
        };
        (a.lerp(b, t) + direction * beyond, direction)
    }

    /// Builds the path along `route`, from `start` along the first leg's lane (in each
    /// leg the lane `choices` picks; `came`: the leg before and the lane taken there).
    fn build(
        &mut self,
        network: &Network,
        route: &VecDeque<Leg>,
        start: f32,
        came: Option<(Leg, LaneChoice)>,
    ) {
        self.clear();
        let legs: Vec<Leg> = route.iter().copied().collect();
        let lanes = choices(network, &legs, came);
        // Which points are on a carriageway (bends judged over `LONG_CHORD`).
        let mut wide = Vec::new();
        let carriageway = |leg: Leg| network.edges[leg.edge as usize].carriageway;
        // The lanes beside the path `s` along the lane of the route's leg `i`.
        let beside = |i: usize, s: f32| {
            let across = network.across(route[i], s);
            let right = carriageway(route[i]) && lanes[i] == LaneChoice::Right;
            (across, if right { across.swap } else { 0.0 })
        };
        let mut from = start;
        for (i, &leg) in route.iter().enumerate() {
            let lane = network.lane_in(leg, lanes[i]);
            let next = route.get(i + 1).copied();
            let to = lane.length() - next.map_or(0.0, |next| corner(network, leg, next));
            self.legs.push((self.length(), from));
            // The lane's points, and more on long straights so that no change of the
            // limit goes unseen.
            let mut s = from;
            self.push(lane.point(s), network.limit(leg, s), beside(i, s));
            for &a in lane.at.iter().filter(|&&a| a > from && a < to).chain([&to]) {
                while a - s > SAMPLE {
                    s += SAMPLE;
                    self.push(lane.point(s), network.limit(leg, s), beside(i, s));
                }
                s = a;
                self.push(lane.point(s), network.limit(leg, s), beside(i, s));
            }
            wide.resize(self.points.len(), carriageway(leg));
            if i == 1 {
                self.after = self.length();
            }
            let Some(next) = next else { break };
            // A quadratic curve from the end of this lane to the start of the next one,
            // bent towards where their directions meet (the midway point when they
            // don't, going straight on or turning round).
            let next_lane = network.lane_in(next, lanes[i + 1]);
            let into = corner(network, leg, next);
            let (p0, p2) = (lane.point(to), next_lane.point(into));
            let (u, v) = (lane.direction(to), next_lane.direction(into));
            let t = (p2 - p0).perp_dot(v) / u.perp_dot(v);
            let p1 = if u.perp_dot(v).abs() > 0.2 && t > 0.0 && t < 3.0 * CORNER {
                p0 + u * t
            } else {
                (p0 + p2) / 2.0
            };
            let limit = network.limit(leg, to).min(network.limit(next, into));
            let (b0, b2) = (beside(i, to), beside(i + 1, into));
            for k in 1..6 {
                let t = k as f32 / 6.0;
                let p = p0 * (1.0 - t) * (1.0 - t) + p1 * 2.0 * t * (1.0 - t) + p2 * t * t;
                let b = (b0.0.lerp(&b2.0, t), b0.1 + (b2.1 - b0.1) * t);
                self.push(p, limit, b);
            }
            self.push(p2, network.limit(next, into), b2);
            wide.resize(self.points.len(), carriageway(leg) && carriageway(next));
            if i == 0 {
                self.seam = Some(self.length());
            }
            from = into;
        }
        self.bends = (0..self.points.len())
            .map(|k| {
                let chord = if wide.get(k) == Some(&true) {
                    LONG_CHORD
                } else {
                    CHORD
                };
                let (back, _) = self.point(self.at[k] - chord);
                let (ahead, _) = self.point(self.at[k] + chord);
                let p = self.points[k];
                let turn = (p - back).angle_to(ahead - p).abs();
                (CORNERING * chord / turn.max(1e-3)).sqrt()
            })
            .collect();
        self.choices = lanes;
    }
}

/// Which indicator a driver heading along `heading` and going from `leg` into `next` along
/// `path` switches on (left, right): the side it turns to, if the way out of the corner
/// turns more than `SIGNAL_TURN` from `heading` where it could have gone another way, and
/// left turning round at a dead end. The way out is judged along the path over
/// `SIGNAL_CHORD`, not into the next corner, but past a short stub (a lane between two
/// close junctions, which may point anywhere) to where it leads. At a roundabout (German
/// rules): none going in or on round the ring, right leaving it.
fn signal(network: &Network, path: &Path, heading: Vec2, leg: Leg, next: Leg) -> [bool; 2] {
    if next.edge == leg.edge {
        return [true, false];
    }
    // At a roundabout: none going in or round, right leaving it.
    let ring = |leg: Leg| network.edges[leg.edge as usize].roundabout;
    match (ring(leg), ring(next)) {
        (_, true) => return [false; 2],
        (true, false) => return [false, true],
        _ => {}
    }
    let Some(seam) = path.seam else {
        return [false; 2];
    };
    if network.next(leg).nth(1).is_none() {
        return [false; 2];
    }
    let stub = path.after - seam < SIGNAL_CHORD / 2.0;
    let to = if stub {
        seam + SIGNAL_CHORD
    } else {
        (seam + SIGNAL_CHORD).min(path.after)
    };
    let (end, direction) = path.point(to);
    let (u, v) = (heading, (end - path.point(seam).0).normalize_or(direction));
    // In the xz plane seen from above (x east, z south) a positive angle turns right.
    let turn = u.angle_to(v);
    if turn.abs() < SIGNAL_TURN {
        [false; 2]
    } else {
        [turn < 0.0, turn > 0.0]
    }
}

/// Which way a route turns at the end of its first leg (left, right; none going straight
/// on, within `SIGNAL_TURN`): by the leg's way into the junction over its last
/// `SIGNAL_CHORD` and the way out over the route's first `SIGNAL_CHORD` past it (its
/// through lanes), as `signal` judges it. None at a U-turn or without a leg after it.
fn turn_side(network: &Network, route: &[Leg]) -> Option<LaneChoice> {
    let (&leg, rest) = route.split_first()?;
    let next = *rest.first()?;
    if next.edge == leg.edge {
        return None;
    }
    let lane = network.lane(leg);
    let length = lane.length();
    let end = lane.point(length);
    let u =
        (end - lane.point((length - SIGNAL_CHORD).max(0.0))).normalize_or(lane.direction(length));
    let start = network.lane(next).point(0.0);
    let (mut left, mut out) = (SIGNAL_CHORD, start);
    for &leg in rest {
        let lane = network.lane(leg);
        out = lane.point(left);
        if lane.length() >= left {
            break;
        }
        left -= lane.length();
    }
    let v = (out - start).normalize_or(u);
    // In the xz plane seen from above (x east, z south) a positive angle turns right.
    let turn = u.angle_to(v);
    if turn.abs() < SIGNAL_TURN {
        None
    } else if turn < 0.0 {
        Some(LaneChoice::Left)
    } else {
        Some(LaneChoice::Right)
    }
}

/// Whether a leg is on a slip road (one-way, single-lane).
fn slip(network: &Network, leg: Leg) -> bool {
    let edge = &network.edges[leg.edge as usize];
    edge.single && edge.oneway != 0
}

/// The lane a driver takes in each leg of `route` (`came`: the leg before it, if any, and
/// the lane it took there): the turn lane to the side the route turns to at the leg's end
/// (`turn_side`) where the leg has one; on a one-way road the exit lane (its turn lane to
/// the right) into a slip road; the one it goes on in after the leg, where that's open
/// from the next leg's start and it goes on straight (or has no other way); else the
/// through lane. Off a slip road onto a one-way road whose merge lane is open from its
/// start, the merge lane, and on in it as long as it goes on (to where it closes into the
/// through lane). The route's last leg (what comes after it isn't known yet): the through
/// lane (`Driver::plan` plans past legs with turn lanes, so a leg's lane never changes once
/// it's planned).
fn choices(network: &Network, route: &[Leg], came: Option<(Leg, LaneChoice)>) -> Vec<LaneChoice> {
    let mut lanes = vec![LaneChoice::Through; route.len()];
    // Whether a leg's turn lane `c` is open at its start (doesn't start as its through lane).
    let open_at_start = |leg: Leg, c: LaneChoice| {
        (network.turn_lane(leg, c))
            .is_some_and(|lane| lane.points[0].distance(network.lane(leg).points[0]) > 0.5)
    };
    let oneway = |leg: Leg| network.edges[leg.edge as usize].oneway != 0;
    for i in (0..route.len().saturating_sub(1)).rev() {
        let (leg, next) = (route[i], route[i + 1]);
        if !network.has_turn_lanes(leg) || next.edge == leg.edge {
            continue;
        }
        // Into the next leg's turn lane where it doesn't start as its through lane.
        let on = Some(lanes[i + 1]).filter(|&c| open_at_start(next, c));
        let choice = network.next(leg).nth(1).is_some();
        let wanted = match turn_side(network, &route[i..]) {
            _ if oneway(leg) && slip(network, next) => Some(LaneChoice::Right),
            Some(side) if choice => Some(side),
            _ => on,
        };
        if let Some(c) = wanted.filter(|&c| network.turn_lane(leg, c).is_some()) {
            lanes[i] = c;
        }
    }
    // Merging: on from a slip road, or from the merge lane before.
    let mut before = came;
    for (i, &leg) in route.iter().enumerate() {
        let merging = before.is_some_and(|(b, c)| {
            oneway(leg) && (slip(network, b) || (c == LaneChoice::Right && oneway(b)))
        });
        if merging && open_at_start(leg, LaneChoice::Right) {
            lanes[i] = LaneChoice::Right;
        }
        before = Some((leg, lanes[i]));
    }
    lanes
}

/// How much of each lane the corner from `leg` into `next` takes up (m).
fn corner(network: &Network, leg: Leg, next: Leg) -> f32 {
    let a = network.lane(leg).length();
    let b = network.lane(next).length();
    CORNER.min(0.4 * a).min(0.4 * b)
}

/// The narrow part a driver's route goes into next (not the one it's in), once its
/// waiting line is within the gap the driver wants to a car standing there (the
/// intelligent driver model's, so it stops comfortably) and `DECIDE`: what it knew of it
/// already (`old`), with how far its front bumper (`overhang` ahead of the front axle) is
/// from the line now.
fn approaching(
    network: &Network,
    driver: &Driver,
    path: &Path,
    overhang: f32,
    old: Option<Approach>,
) -> Option<Approach> {
    let v = driver.speed;
    let reach = (DECIDE + driver.temper.wanted_gap(v, 0.0)).min(LOOKAHEAD);
    let route = &driver.route;
    for i in 0..route.len().saturating_sub(1) {
        let Some(entry) = network.narrows.entry(route, i) else {
            continue;
        };
        let line = match entry.line {
            AtLine::Ahead(k, s) => path.at_lane(k, s),
            AtLine::Passed => f32::NEG_INFINITY,
            // From another narrow part: before the corner into this one.
            AtLine::None => path.legs[i + 1].0 - 2.0 * CORNER,
        };
        let to_line = line - driver.along - overhang;
        if to_line > reach {
            return None;
        }
        return Some(match old {
            Some(old) if old.part == entry.part && old.end == entry.end => {
                Approach { to_line, ..old }
            }
            _ => Approach {
                part: entry.part,
                end: entry.end,
                to_line,
                go: false,
                held: false,
                waited: 0.0,
            },
        });
    }
    None
}

/// The junctions on `route` within `SEE` of the front axle (`along` the path), with
/// where each one's leg in ends along `path`; and the one of `old` it's going through, its
/// leg in behind it now.
fn crossings_ahead(
    network: &Network,
    route: &VecDeque<Leg>,
    path: &Path,
    along: f32,
    old: &mut Vec<JunctionAhead>,
) {
    let junctions = &network.junctions;
    old.retain(|c| {
        let length = junctions.list[c.junction as usize].turns[c.turn].length;
        c.entry < along
            && along - c.entry < length + 2.0 * CORNER + 10.0
            && !route.contains(&c.entrance)
    });
    for i in 0..route.len().saturating_sub(1) {
        let entry = path.at_lane(i, network.lane(route[i]).length());
        if entry - along > SEE {
            break;
        }
        if let Some((junction, turn)) = junctions.crossing(network, route, i) {
            old.push(JunctionAhead {
                junction,
                turn,
                entrance: route[i],
                entry,
            });
        }
    }
}

/// The first junction ahead where a driver's way meets others' (`Junction::meets`), once
/// it's within the gap the driver wants to a car standing where it would wait and `DECIDE`
/// (as `approaching`): what it knew of it already (`driver.give`), with how far its front
/// bumper (`overhang` ahead of the front axle) is from where it would wait.
fn yielding(network: &Network, driver: &Driver, overhang: f32) -> Option<Yielding> {
    let reach = (DECIDE + driver.temper.wanted_gap(driver.speed, 0.0)).min(LOOKAHEAD);
    for c in &driver.crossings {
        let junction = &network.junctions.list[c.junction as usize];
        let turn = &junction.turns[c.turn];
        let wait = junction.entrances[turn.entrance].wait;
        let to_line = c.entry - wait - driver.along - overhang;
        // Past the line it goes on whatever (others see it going by where it is).
        if to_line < -COMMITTED || !junction.meets(c.turn) {
            continue;
        }
        if to_line > reach {
            return None;
        }
        return Some(match driver.give {
            Some(old) if old.junction == c.junction && old.turn == c.turn => {
                Yielding { to_line, ..old }
            }
            _ => Yielding {
                junction: c.junction,
                turn: c.turn,
                to_line,
                go: false,
                held: false,
                waited: 0.0,
                stood: false,
                // By its own generator's state and the junction, not taking a number
                // from it (that would change the ways it picks).
                blind: Rng(driver.rng.0 ^ u64::from(c.junction).wrapping_mul(BLIND_HASH) | 1)
                    .next()
                    < driver.temper.blind,
            },
        });
    }
    None
}

/// How long something `d` away going `v` takes to get there speeding up at `a` (s).
fn time_to(d: f32, v: f32, a: f32) -> f32 {
    if d <= 0.0 {
        0.0
    } else if a < 1e-3 {
        d / v.max(0.1)
    } else {
        ((v * v + 2.0 * a * d).sqrt() - v) / a
    }
}

/// Who goes at the junctions (`junctions.rs` has the rules), among the drivers coming up
/// to one where their way meets others' (`yielding`). One that gives way goes if it's
/// through each point where its way meets one with priority (its back `CLEAR_BEHIND`
/// past it) its temperament's gap (and `MERGE_TIME` where they merge) before anyone
/// coming that way gets there: traffic drivers by their route, going on at their speed or
/// speeding up from a crawl (not those held where they wait, nor those standing farther
/// back than `STANDING_NEAR`: held up in a queue); once it has waited `PATIENCE`, not
/// those who can still stop comfortably where they'd wait (they let it in). Players'
/// cars heading for any point where its way meets another count whatever the rules
/// (traffic never counts on a player giving way). One with priority waits only for one
/// already going there that wouldn't be through before it gets there. Held, a driver
/// stops where it waits (as for a car standing there). At a stop it stands still first.
/// Past where it waits (`COMMITTED`), or unable to stop comfortably before it once going,
/// it goes on whatever happens; one going without looking (`Temperament::blind`) just
/// goes. Who decides first: who's been held longer, then the lower id, and those deciding
/// later see those let go as going (right before left with all sides waiting lets one go).
/// At traffic lights (`lights.rs`; `clock`: the server's, s) a driver is held on red, red
/// and amber, and amber where it can stop, whatever else (and isn't counted as waiting
/// then); on green only those of its own phase have rules. Each realm on its own.
fn give_way(
    network: &Network,
    cars: &mut [(&mut TrafficCar, Realm)],
    vehicles: &[Vehicle],
    clock: f64,
    dt: f32,
) {
    // Who decides, in the order they do.
    let mut order: Vec<(Realm, u32, f32, u32, usize)> = (cars.iter().enumerate())
        .filter_map(|(k, (car, realm))| {
            let give = car.driver.as_ref()?.give?;
            Some((*realm, give.junction, give.waited, car.id, k))
        })
        .collect();
    if order.is_empty() {
        return;
    }
    order.sort_by(|a, b| {
        (a.0.0.cmp(&b.0.0))
            .then(a.1.cmp(&b.1))
            .then(b.2.total_cmp(&a.2))
            .then(a.3.cmp(&b.3))
    });
    // Who's coming to which junction: (realm, junction, car, its crossing).
    let mut coming: Vec<(u32, u32, usize, usize)> = Vec::new();
    for (k, (car, realm)) in cars.iter().enumerate() {
        let Some(driver) = &car.driver else { continue };
        for (i, c) in driver.crossings.iter().enumerate() {
            coming.push((realm.0, c.junction, k, i));
        }
    }
    coming.sort_unstable();
    let mut here = Vec::new();
    for (realm, junction, _, _, k) in order {
        let from = coming.partition_point(|c| (c.0, c.1) < (realm.0, junction));
        let to = coming.partition_point(|c| (c.0, c.1) <= (realm.0, junction));
        here.clear();
        here.extend(coming[from..to].iter().map(|c| (c.2, c.3)));
        let (go, stood, red) = may_go(network, cars, vehicles, (realm, clock), &here, k);
        let give = cars[k].0.driver.as_mut().unwrap().give.as_mut().unwrap();
        give.go = go;
        give.held = !go;
        give.stood |= stood;
        if !go && !red {
            give.waited += dt;
        }
    }
}

/// Whether the driver of `cars[k]` (coming up to a junction) may go there, whether it
/// has stood still at a stop, and whether a light holds it (`give_way`); `vehicles`: the
/// cars' (as `cars`) then players'; `here`: the drivers coming to that junction (their car,
/// their crossing); `clock`: the server's (s).
fn may_go(
    network: &Network,
    cars: &[(&mut TrafficCar, Realm)],
    vehicles: &[Vehicle],
    (realm, clock): (Realm, f64),
    here: &[(usize, usize)],
    k: usize,
) -> (bool, bool, bool) {
    let car = &*cars[k].0;
    let driver = car.driver.as_ref().unwrap();
    let give = driver.give.unwrap();
    let temper = driver.temper;
    let v = driver.speed;
    let junction = &network.junctions.list[give.junction as usize];
    let turn = &junction.turns[give.turn];
    let phase = (junction.lights.as_ref()).map(|l| (l, l.phase[turn.entrance]));
    // Let go, it goes on once it can't stop (at lights, firmly: amber is short).
    let braking = if phase.is_some() {
        temper.braking.max(lights::AMBER_BRAKING)
    } else {
        temper.braking
    };
    if give.to_line < -COMMITTED || (give.go && v * v / (2.0 * braking) > give.to_line + 0.5) {
        return (true, give.stood, false);
    }
    if let Some((lights, _)) = phase {
        match lights.light(turn.entrance, clock) {
            lights::Light::Green => {}
            // Too near to stop, or first at the line having waited on green for others
            // (turning left): it clears the junction on amber, if nothing's coming.
            lights::Light::Amber
                if v * v / (2.0 * braking) > give.to_line
                    || (give.waited > 0.0 && give.to_line < STOPPED_AT) => {}
            _ => return (false, give.stood, true),
        }
    }
    if give.blind {
        return (true, give.stood, false);
    }
    let mut stood = give.stood;
    if phase.is_none() && junction.entrances[turn.entrance].rule == junctions::Rule::Stop && !stood
    {
        if v < STANDING && give.to_line < STOPPED_AT {
            stood = true;
        } else {
            return (false, false, false);
        }
    }
    let Some(mine) =
        (driver.crossings.iter()).find(|c| c.junction == give.junction && c.turn == give.turn)
    else {
        return (true, stood, false);
    };
    let overhang = |car: &TrafficCar| car.hull.half.z - car.wheels.wheelbase / 2.0;
    let length = 2.0 * car.hull.half.z;
    // At lights, no room past the junction (something standing in its way out, past its
    // line): it doesn't go in, to stand in the others' way when their green comes.
    let room = mine.entry + turn.length + length + STANDSTILL_GAP;
    let path = &driver.path;
    let wheelbase = car.wheels.wheelbase;
    let range = room - driver.along;
    if phase.is_some()
        && let Some((_, gap, speed)) =
            ahead(path, driver.along, (vehicles, k), wheelbase, |_| 0.0, range)
        && speed < CRAWLING
        && gap > give.to_line
        && driver.along + overhang(car) + gap < room
    {
        return (false, stood, false);
    }
    let visitors = &vehicles[cars.len()..];
    let patient = give.waited < PATIENCE;
    let position = car.body.position.xz();
    let forward = (car.body.rotation * Vec3::NEG_Z)
        .xz()
        .normalize_or(Vec2::NEG_Y);
    let moving = |v: f32, a: f32| if v > MOVING { 0.0 } else { a };
    for c in (junction.conflicts.iter()).filter(|c| c.turns.contains(&give.turn)) {
        let (s, o) = if c.turns[0] == give.turn {
            (0, 1)
        } else {
            (1, 0)
        };
        // At lights only the rules between legs of the same phase count (the others are
        // red: only those still going through are let through first).
        let from = junction.turns[c.turns[o]].entrance;
        let yields = c.yields == Some(s) && phase.is_none_or(|(l, p)| l.phase[from] == p);
        // Its front bumper to the point, and until it's through there.
        let reach = mine.entry + c.at[s] - driver.along - overhang(car);
        let needs = time_to(reach + length + CLEAR_BEHIND, v, temper.acceleration)
            + temper.gap
            + if c.merge { MERGE_TIME } else { 0.0 };
        let gets_there = time_to(reach, v, moving(v, temper.acceleration));
        for &(m, i) in here.iter().filter(|&&(m, _)| m != k) {
            let other = &*cars[m].0;
            let Some(them) = &other.driver else { continue };
            let theirs = them.crossings[i];
            if theirs.turn != c.turns[o] {
                continue;
            }
            let at = them
                .give
                .filter(|g| g.junction == give.junction && g.turn == theirs.turn);
            let (speed, braking) = (them.speed, them.temper.braking);
            // Past the line, or let go and too near it to stop comfortably (not those who
            // could still stop, nor those standing in a queue behind one held).
            let wait = junction.entrances[junction.turns[theirs.turn].entrance].wait;
            let past = theirs.entry - wait - them.along - overhang(other) < -COMMITTED;
            let stops = speed * speed / (2.0 * braking) + speed * REACTION + 1.0;
            let going = past || at.is_some_and(|g| g.go && g.to_line < stops);
            // Held where they wait, creeping up to it or braking enough to stop there: not
            // coming.
            let braked = speed * speed / (2.0 * braking);
            if at.is_some_and(|g| !g.go && (speed < CRAWLING || g.to_line > braked)) {
                continue;
            }
            let d = theirs.entry + c.at[o] - them.along - overhang(other);
            let through = d + 2.0 * other.hull.half.z + CLEAR_BEHIND;
            if through < 0.0 || d > SEE {
                continue;
            }
            // Standing in a queue short of the point (even past its line): not coming.
            if speed < CRAWLING && them.blocked && d > CLEAR_BEHIND {
                continue;
            }
            if yields {
                // Held up in a queue.
                if speed < CRAWLING && !going && d > STANDING_NEAR {
                    continue;
                }
                // Waited long: those who can still stop let it in.
                if !patient && !going && at.is_none_or(|g| g.to_line > stops) && d > stops {
                    continue;
                }
                let arrives = time_to(d, speed, moving(speed, them.temper.acceleration));
                if arrives < needs {
                    return (false, stood, false);
                }
            } else if going {
                // One going: let it through first.
                let clears = time_to(through, speed, them.temper.acceleration);
                let merge = if c.merge { MERGE_TIME } else { 0.0 };
                if gets_there < clears + LET_THROUGH + merge {
                    return (false, stood, false);
                }
            }
        }
        // Players' cars heading for the point (not one behind it in its own lane).
        for other in visitors.iter().filter(|o| o.realm == realm) {
            let to = c.point - other.at;
            let d = to.length();
            let behind =
                (other.at - position).dot(forward) < 0.0 && other.forward.dot(forward) > 0.7;
            if d > SEE || behind {
                continue;
            }
            let speed = other.velocity.length();
            let closing = other.velocity.dot(to) / d.max(1e-3);
            let miss = other.velocity.normalize_or_zero().perp_dot(to).abs();
            let arrives = if d < other.half_length + 2.0 && speed > CRAWLING {
                0.0
            } else if closing > CRAWLING && miss < PLAYER_MISS {
                (d - other.half_length) / closing
            } else {
                continue;
            };
            if arrives < needs {
                return (false, stood, false);
            }
        }
    }
    (true, stood, false)
}

/// Who goes into the narrow parts drivers are coming up to (`network::Narrows`; user's
/// decisions): a driver goes in unless someone inside comes the other way (traffic drivers
/// by their route, players' cars and wrecks, `visitors` and crashed `cars`, by being inside
/// its lane box, whichever way they point), or someone has been held at the other end since
/// before it came; else it's held at its waiting line. Drivers going the same way follow
/// each other in. Who came first: who's been held longer, then the lower id. Past its line
/// a driver goes on whatever happens; before it, one let in is held again only for a
/// player's car or a wreck inside. Each realm on its own.
fn admit(
    network: &Network,
    cars: &mut [(&mut TrafficCar, Realm)],
    visitors: &[(Vec2, Realm)],
    dt: f32,
) {
    let narrows = &network.narrows;
    let mut parts: Vec<(u32, u32)> = (cars.iter())
        .filter_map(|(car, realm)| Some((realm.0, car.driver.as_ref()?.narrow?.part)))
        .collect();
    if parts.is_empty() {
        return;
    }
    parts.sort_unstable();
    parts.dedup();
    for (realm, part) in parts {
        let realm = Realm(realm);
        let narrow = &narrows.parts[part as usize];
        let ours = |r: &Realm| *r == realm;
        // A player's car or a wreck inside.
        let blocked = (visitors.iter().filter(|v| ours(&v.1)).map(|v| v.0))
            .chain(
                (cars.iter())
                    .filter(|(car, r)| ours(r) && car.driver.is_none())
                    .map(|(car, _)| car.body.position.xz()),
            )
            .any(|p| narrow.inside(network, p, 0.0));
        // Which ways drivers are going through: those inside, those let in.
        let mut going = [false; 2];
        for (car, _) in cars.iter().filter(|(_, r)| ours(r)) {
            let Some(driver) = &car.driver else {
                continue;
            };
            let leg = driver.route[0];
            if narrows.of(leg.edge) == Some(part)
                && let Some(way) = narrow.way(leg)
            {
                going[way] = true;
            }
        }
        // The farthest from its line of those let in that can still stop, each way.
        let mut last_in = [f32::NEG_INFINITY; 2];
        let mut waiting = Vec::new();
        for (k, (car, _)) in cars.iter_mut().enumerate().filter(|(_, (_, r))| ours(r)) {
            let id = car.id;
            let Some(approach) = (car.driver.as_mut())
                .and_then(|driver| driver.narrow.as_mut())
                .filter(|approach| approach.part == part)
            else {
                continue;
            };
            if approach.to_line < -COMMITTED {
                approach.go = true;
            } else if blocked {
                approach.go = false;
            }
            if approach.go {
                approach.held = false;
                going[approach.end] = true;
                if approach.to_line >= -COMMITTED {
                    last_in[approach.end] = last_in[approach.end].max(approach.to_line);
                }
            } else {
                waiting.push((approach.waited, id, k));
            }
        }
        // First come, first served.
        waiting.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut came = [false; 2];
        for (_, _, k) in waiting {
            let approach = cars[k].0.driver.as_mut().unwrap().narrow.as_mut().unwrap();
            let end = approach.end;
            // One let in behind it on the same way: it goes too.
            let followed = last_in[end] > approach.to_line;
            approach.go = !blocked && !going[1 - end] && (followed || !came[1 - end]);
            approach.held = !approach.go;
            if approach.go {
                going[end] = true;
            } else {
                approach.waited += dt;
            }
            came[end] = true;
        }
    }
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

impl Driver {
    /// Where its front axle is on `path` (beside it, passing), and the path's direction
    /// there.
    fn front(&self, path: &Path) -> (Vec2, Vec2) {
        let (point, direction) = path.point(self.along);
        let offset = self.overtake.map_or(0.0, |o| o.offset)
            + self
                .lanes
                .map_or(0.0, |l| l.offset(path.beside(self.along)));
        (point + overtaking::left(direction) * offset, direction)
    }

    /// Plans the route at least `LOOKAHEAD` past the front axle, and past the last leg
    /// with turn lanes by `SIGNAL_CHORD` (so which lane it takes there is settled,
    /// `choices`): at each junction a way at random, wide roads more likely, turning
    /// round at dead ends (the route ends at a one-way road's). Whether it planned more.
    fn plan(&mut self, network: &Network) -> bool {
        let mut planned = false;
        let mut ahead = -self.start - self.along;
        for &leg in &self.route {
            ahead += network.lane(leg).length();
        }
        let unsettled = |route: &VecDeque<Leg>| {
            let mut after = 0.0;
            for &leg in route.iter().rev() {
                if after >= SIGNAL_CHORD {
                    return false;
                }
                if network.has_turn_lanes(leg) {
                    return true;
                }
                after += network.lane(leg).length();
            }
            false
        };
        while ahead < LOOKAHEAD || (unsettled(&self.route) && self.route.len() < 64) {
            let last = *self.route.back().unwrap();
            let ways: Vec<Leg> = network.next(last).collect();
            let next = if ways.is_empty() {
                match network.turn_back(last) {
                    Some(back) => back,
                    None => break,
                }
            } else {
                let weights = ways
                    .iter()
                    .map(|way| network.edges[way.edge as usize].width.powi(2));
                ways[self.rng.pick(weights)]
            };
            ahead += network.lane(next).length();
            self.route.push_back(next);
            planned = true;
        }
        planned
    }
}

/// Where cars may appear, and the meshes and materials they're made of.
#[derive(Resource)]
struct Spawner {
    /// (leg, distance along its lane, position) every `SPAWN_STEP` along the roads the
    /// way they may be driven (not two-way single-lane ones, nor between them and their
    /// waiting lines: someone may be coming the other way).
    spots: Vec<(Leg, f32, Vec2)>,
    rng: Rng,
    /// The first cars may appear nearer, before anything is seen.
    started: bool,
}

impl Spawner {
    fn new(network: &Network) -> Self {
        // Not between a narrow part and its waiting lines either (nearer its end than
        // they are, along the road).
        let ends: Vec<(Vec2, f32)> = (network.narrows.parts.iter())
            .flat_map(|part| {
                let first = network.lane(part.legs[0]).points[0];
                let last = *network
                    .lane(*part.legs.last().unwrap())
                    .points
                    .last()
                    .unwrap();
                [first, last].into_iter().zip(&part.ends).map(|(p, end)| {
                    let before = end.lines.iter().map(|l| l.before).fold(0.0, f32::max);
                    (p, before + 5.0)
                })
            })
            .collect();
        let near_narrow = |p: Vec2| ends.iter().any(|&(q, r)| p.distance(q) < r);
        let mut spots = Vec::new();
        let edges = &network.edges;
        for e in (0..edges.len()).filter(|&e| !edges[e].single || edges[e].oneway != 0) {
            for forward in [true, false] {
                let leg = Leg {
                    edge: e as u32,
                    forward,
                };
                if !network.legal(leg) {
                    continue;
                }
                let lane = network.lane(leg);
                let mut s = SPAWN_STEP / 2.0;
                while s < lane.length() {
                    if !near_narrow(lane.point(s)) {
                        spots.push((leg, s, lane.point(s)));
                    }
                    s += SPAWN_STEP;
                }
            }
        }
        Self {
            spots,
            rng: Rng(0x2545_f491_4f6c_dd1d),
            started: false,
        }
    }
}

/// Keeps the number of cars around each player at what's asked for: new ones appear out
/// of everyone's sight on the roads around the player with the fewest, ones left far
/// behind by everyone go (and when there are too many, the one farthest from anyone,
/// among those only near players with too many). Players near each other share the cars
/// around them, so the traffic is as dense where many drive as where one does. Each realm
/// has traffic of its own, around its own players.
#[allow(clippy::too_many_arguments)]
fn populate(
    mut commands: Commands,
    traffic: Res<Traffic>,
    network: Res<Network>,
    terrain: Res<Terrain>,
    mut spawner: ResMut<Spawner>,
    mut numbers: ResMut<CarNumbers>,
    catalogue: Res<Current>,
    players: Query<(&Transform, Option<&Realm>), With<Anchor>>,
    others: Query<(Entity, &TrafficCar, Option<&Realm>)>,
) {
    // Each realm's players and cars.
    type Realms<'a> = HashMap<Realm, (Vec<Vec2>, Vec<(Entity, &'a TrafficCar)>)>;
    let mut realms: Realms = HashMap::new();
    for (transform, realm) in &players {
        let entry = realms.entry(Realm::of(realm)).or_default();
        entry.0.push(transform.translation.xz());
    }
    for (entity, car, realm) in &others {
        let entry = realms.entry(Realm::of(realm)).or_default();
        entry.1.push((entity, car));
    }
    let mut started = true;
    for (realm, (centres, cars)) in realms {
        if centres.is_empty() {
            // Nobody's left there.
            for (entity, _) in cars {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let around = Around {
            realm,
            wanted: traffic.cars_in(realm),
            centres: &centres,
            cars: &cars,
        };
        started &= around.populate(
            &mut commands,
            &catalogue,
            &network,
            &terrain,
            &mut spawner,
            &mut numbers,
        );
    }
    spawner.started |= started && !players.is_empty();
}

/// The players of a realm, and its traffic.
struct Around<'a> {
    realm: Realm,
    /// How many cars each player should have around them.
    wanted: usize,
    centres: &'a [Vec2],
    cars: &'a [(Entity, &'a TrafficCar)],
}

impl Around<'_> {
    /// Spawns or despawns a car, if any needs to, and says whether every player had
    /// what they asked for or no room for more (the start is over).
    fn populate(
        &self,
        commands: &mut Commands,
        catalogue: &Shared,
        network: &Network,
        terrain: &Terrain,
        spawner: &mut Spawner,
        numbers: &mut CarNumbers,
    ) -> bool {
        let centres = self.centres;
        let wanted = self.wanted;
        let nearest =
            |p: Vec2| (centres.iter().map(|c| c.distance(p))).fold(f32::INFINITY, f32::min);
        // The cars that stay, and how many are around each player.
        let mut kept = Vec::new();
        let mut around = vec![0; centres.len()];
        for &(entity, car) in self.cars {
            let p = car.body.position.xz();
            let reach = if car.driver.is_some() {
                DESPAWN
            } else {
                DESPAWN_CRASHED
            };
            if nearest(p) > reach {
                commands.entity(entity).despawn();
                continue;
            }
            for (count, c) in around.iter_mut().zip(centres) {
                *count += usize::from(c.distance(p) <= DESPAWN);
            }
            kept.push((entity, p));
        }
        // Too many: the car farthest from anyone, whose players all have too many.
        let surplus = kept
            .iter()
            .filter(|&&(_, p)| {
                (around.iter().zip(centres))
                    .all(|(&count, c)| c.distance(p) > DESPAWN || count > wanted)
            })
            .max_by(|a, b| nearest(a.1).total_cmp(&nearest(b.1)));
        if around.iter().any(|&count| count > wanted)
            && let Some(&(entity, _)) = surplus
        {
            commands.entity(entity).despawn();
            return false;
        }
        // Too few: one more around the player who has the fewest.
        let Some((lacking, _)) = (around.iter().enumerate())
            .filter(|&(_, &count)| count < wanted)
            .min_by_key(|&(_, &count)| count)
        else {
            return true;
        };
        let center = centres[lacking];

        // A spot on the roads in the ring around that player, out of everyone's sight and
        // clear of every other car.
        let near = if spawner.started {
            SPAWN_NEAR
        } else {
            SPAWN_FIRST
        };
        // On the motorway room for the speed (`SPAWN_TIME`).
        let gap = |i: usize| {
            let (leg, s, _) = spawner.spots[i];
            if network.edges[leg.edge as usize].carriageway {
                SPAWN_GAP.max(SPAWN_TIME * network.limit(leg, s))
            } else {
                SPAWN_GAP
            }
        };
        let taken: Vec<Vec2> = (kept.iter().map(|&(_, p)| p))
            .chain(centres.iter().copied())
            .collect();
        let free: Vec<usize> = (0..spawner.spots.len())
            .filter(|&i| {
                let p = spawner.spots[i].2;
                p.distance(center) < SPAWN_FAR
                    && nearest(p) > near
                    && terrain.inside(p.x, p.y)
                    && taken.iter().all(|t| t.distance(p) > gap(i))
            })
            .collect();
        if free.is_empty() {
            return true;
        }
        let rng = &mut spawner.rng;
        let (leg, s, _) =
            spawner.spots[free[(rng.next() * free.len() as f32) as usize % free.len()]];
        let chassis = rng.pick(catalogue.chassis.iter().map(|chassis| chassis.traffic));
        // Mostly a dull factory paint (any, so that one chassis doesn't make all traffic
        // look alike), now and then one from a paint shop, as players' cars might be.
        let shop = catalogue.shop_paints();
        let factory: Vec<usize> = (0..catalogue.paints.len())
            .filter(|&paint| !catalogue.paints[paint].shop)
            .collect();
        let paint = if rng.next() < PAINTED && !shop.is_empty() {
            shop[(rng.next() * shop.len() as f32) as usize % shop.len()]
        } else if factory.is_empty() {
            catalogue.chassis[chassis].paint
        } else {
            factory[(rng.next() * factory.len() as f32) as usize % factory.len()]
        };
        let temper = Temperament::roll(rng);
        let seed = rng.0;
        let cars = (catalogue, network, terrain);
        let mut car = TrafficCar::new(cars, chassis, paint, leg, s, temper, seed);
        car.id = numbers.take();
        commands.spawn((
            Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
            car,
            self.realm,
        ));
        false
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
        let wheels = car.wheels;
        let mut driver = Driver {
            route: VecDeque::from([leg]),
            start: s,
            along: 0.0,
            rear: Vec2::ZERO,
            speed: 0.0,
            temper,
            rng: Rng(seed | 1),
            path: Path::default(),
            braking: false,
            indicators: None,
            narrow: None,
            crossings: Vec::new(),
            give: None,
            overtake: None,
            behind: 0.0,
            rest: 0.0,
            blocked: false,
            came: None,
            lanes: None,
            joining: false,
            honker: horns::Honker::new(seed),
            shifter: Shifter::new(
                // Half the cars of a chassis with automatic trims are automatics (user's
                // decision), by a bit of the driver's seed.
                (seed >> 40 & 1 == 1)
                    .then(|| Powertrain::automatic(catalogue, chassis))
                    .flatten()
                    .unwrap_or_else(|| Powertrain::factory(catalogue, chassis)),
                temper.eager,
            ),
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
        driver.speed = share * temper.speed * lowest;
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
        car
    }

    /// A car of `chassis` and `paint` (in `catalogue`) without a driver, at the origin.
    fn parked(catalogue: &Shared, chassis: usize, paint: usize) -> Self {
        let model = &catalogue.chassis[chassis];
        let wheels = model.wheels();
        let mut hull = body_box(model, &model.wheels);
        let top = hull.center.y + hull.half.y;
        hull.center.y = top / 2.0;
        hull.half.y = top / 2.0;
        let unsprung = |axle| crate::car::factory_unsprung(catalogue, chassis, axle);
        let mass = crate::car::factory_body(catalogue, chassis)
            + DRIVETRAIN_MASS
            + 2.0 * (unsprung(0) + unsprung(1));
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
            body,
            hull,
            wheels,
            driver: None,
            rolled: 0.0,
            steer: 0.0,
            still: 0.0,
            gone: false,
        }
    }

    /// Where its centre of mass is, for a car that `looks` so (its `Transform`).
    pub fn transform(&self, looks: &Looks) -> Transform {
        let rotation = self.body.rotation;
        Transform::from_translation(self.body.position - rotation * looks.body_offset)
            .with_rotation(rotation)
    }

    /// What moves on it, for a car that `looks` so: the wheels roll and the front ones
    /// steer, on a suspension at rest; the engine as the driver drives it (idling once
    /// crashed).
    pub fn motion(&self, looks: &Looks) -> Motion {
        Motion {
            wheels: std::array::from_fn(|corner| {
                let axle = &looks.axles[corner / 2];
                WheelMotion {
                    theta: axle.geometry.design_angle(),
                    steer: if corner < 2 { self.steer } else { 0.0 },
                    spin: self.rolled / axle.radius,
                    flat: false,
                }
            }),
            engine: (self.driver.as_ref()).map_or_else(
                || powertrain::idling(&looks.build.catalogue, self.chassis),
                |d| d.shifter.run(),
            ),
            // Traffic never reverses; a wreck's hazards blink until it goes.
            lamps: Lamps {
                braking: self.driver.as_ref().is_some_and(|d| d.braking),
                reversing: false,
                indicators: match &self.driver {
                    Some(driver) => (driver.overtake.and_then(|o| o.indicators()))
                        .or(driver.lanes.and_then(|l| l.indicators()))
                        .or(driver.indicators)
                        .unwrap_or_default(),
                    None if self.crashed => Lamps::HAZARDS,
                    None => [false; 2],
                },
                horn: self.driver.as_ref().is_some_and(|d| d.honker.honking()),
            },
        }
    }

    /// How fast its centre of mass moves, for a car that `looks` so.
    pub fn center_velocity(&self, looks: &Looks) -> Vec3 {
        let body = &self.body;
        let arm = -(body.rotation * looks.body_offset);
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
    fn placed_hull(&self) -> Obb {
        self.hull.placed(self.body.position, self.body.rotation)
    }
}

/// What's on the road, for drivers to keep their distance to: where, how fast, and
/// how long and wide (half, m).
struct Vehicle {
    at: Vec2,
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
}

impl Vehicle {
    fn of(body: &RigidBody, hull: &Obb, realm: Option<&Realm>) -> Self {
        Self {
            queued: false,
            passing: false,
            traffic: false,
            merging: false,
            changing: 0.0,
            realm: Realm::of(realm),
            at: body.position.xz(),
            velocity: body.velocity.xz(),
            forward: (body.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y),
            half_length: hull.half.z,
            half_width: hull.half.x,
        }
    }
}

impl TrafficCar {
    /// What's on the road for others: where it is, and whether its driver is held up or
    /// passing.
    fn vehicle(&self, realm: Option<&Realm>) -> Vehicle {
        let mut vehicle = Vehicle::of(&self.body, &self.hull, realm);
        vehicle.traffic = true;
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

/// Moves every traffic car on: drivers along their routes, crashed cars as loose bodies;
/// then the cars that touch each other or a player's crash (each realm on its own).
#[allow(clippy::type_complexity)]
fn step(
    mut commands: Commands,
    (time, real, fixed): (Res<Time>, Res<Time<Real>>, Res<Time<Fixed>>),
    (terrain, network): (Res<Terrain>, Res<Network>),
    mut traffic: Query<(Entity, &mut TrafficCar, Option<&Realm>)>,
    (visitors, honking): (
        Query<(&Visitor, Option<&Realm>)>,
        Query<(Entity, &Visitor, Option<&Realm>)>,
    ),
    mut honked: Local<std::collections::HashSet<Entity>>,
    #[cfg(any(test, not(target_arch = "wasm32")))] load: Option<ResMut<crate::net::server::Load>>,
) {
    #[cfg(any(test, not(target_arch = "wasm32")))]
    let started = std::time::Instant::now();
    let dt = time.delta_secs();
    let vehicles: Vec<Vehicle> = (traffic.iter())
        .map(|(_, car, realm)| car.vehicle(realm))
        .chain((visitors.iter()).map(|(v, realm)| Vehicle::of(&v.body, &v.hull, realm)))
        .collect();
    // Who goes into the narrow parts ahead.
    {
        let at: Vec<(Vec2, Realm)> = (visitors.iter())
            .map(|(v, realm)| (v.body.position.xz(), Realm::of(realm)))
            .collect();
        let mut cars: Vec<_> = traffic.iter_mut().collect();
        let mut cars: Vec<(&mut TrafficCar, Realm)> = (cars.iter_mut())
            .map(|(_, car, realm)| (&mut **car, Realm::of(*realm)))
            .collect();
        admit(&network, &mut cars, &at, dt);
        // The traffic lights go by the clock the cars' states are stamped on.
        give_way(
            &network,
            &mut cars,
            &vehicles,
            crate::net::stamp(&real, &fixed),
            dt,
        );
    }
    let mut contacts = Vec::new();
    for (i, (entity, mut car, _)) in traffic.iter_mut().enumerate() {
        if car.driver.is_some() {
            drive(&mut car, i, &vehicles, &network, &terrain, dt);
        } else if !car.gone {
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
            if let Some(driver) = car.driver.as_mut() {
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
        for (entity, visitor, realm) in &honking {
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

    // Knocks between traffic cars.
    let mut pairs = traffic.iter_combinations_mut();
    while let Some([(_, mut a, ra), (_, mut b, rb)]) = pairs.fetch_next() {
        if Realm::of(ra) != Realm::of(rb) || a.gone || b.gone {
            continue;
        }
        if let Some(contact) = a.placed_hull().contact(&b.placed_hull()) {
            crash(&mut a);
            crash(&mut b);
            collision::resolve(&mut a.body, Some(&mut b.body), &[contact], OBSTACLE, dt);
        }
    }
    // Players' cars: only the traffic car is moved (the player's is pushed off on its own
    // side).
    for (visitor, realm) in &visitors {
        let hull = visitor
            .hull
            .placed(visitor.body.position, visitor.body.rotation);
        for (_, mut car, _) in (traffic.iter_mut())
            .filter(|(_, car, r)| Realm::of(*r) == Realm::of(realm) && !car.gone)
        {
            if let Some(contact) = car.placed_hull().contact(&hull) {
                // (Any knock crashes a traffic car.)
                let mut other = visitor.body.clone();
                collision::resolve(&mut car.body, Some(&mut other), &[contact], OBSTACLE, dt);
                crash(&mut car);
            }
        }
    }
    #[cfg(any(test, not(target_arch = "wasm32")))]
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
    car.crashed = true;
    car.still = 0.0;
}

/// The nearest thing ahead of `vehicles[me]` reaching into its way along `path` (from its
/// front axle `along` it; `offset` left of it, passing) within `range`: which, its gap
/// (from the front bumper, the front axle `wheelbase` / 2 ahead of the middle, to its back)
/// and its speed along the way. A car coming the other way only counts once it's on the
/// way (its middle within `ONCOMING`).
fn ahead(
    path: &Path,
    along: f32,
    (vehicles, me): (&[Vehicle], usize),
    wheelbase: f32,
    offset: impl Fn(usize) -> f32,
    range: f32,
) -> Option<(usize, f32, f32)> {
    let mine = &vehicles[me];
    let first = path.at.partition_point(|&a| a <= along);
    let mut leader: Option<(usize, f32, f32)> = None;
    for (j, other) in vehicles.iter().enumerate() {
        if j == me
            || other.realm != mine.realm
            || other.at.distance_squared(mine.at) > (range + 10.0).powi(2)
        {
            continue;
        }
        for k in first.saturating_sub(1)..path.points.len().saturating_sub(1) {
            let start = path.at[k] - along;
            if start > range {
                break;
            }
            let d = path.points[k + 1] - path.points[k];
            let direction = d.normalize_or_zero();
            let a = path.points[k] + overtaking::left(direction) * offset(k);
            let t = ((other.at - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            // How far it reaches across the way; a car coming the other way only counts
            // once it's on it.
            let across = other.half_length * other.forward.perp_dot(direction).abs()
                + other.half_width * other.forward.dot(direction).abs();
            let coming = other.velocity.dot(direction) < -1.0;
            let width = if coming {
                ONCOMING
            } else {
                mine.half_width + across + IN_LANE
            };
            if other.at.distance_squared(a + d * t) > width * width {
                continue;
            }
            let to = start + t * (path.at[k + 1] - path.at[k]);
            let gap = to - other.half_length - (mine.half_length - wheelbase / 2.0);
            if to > -0.5 * mine.half_length && leader.is_none_or(|(_, g, _)| gap < g) {
                leader = Some((j, gap, other.velocity.dot(direction).max(0.0)));
            }
            break;
        }
    }
    leader
}

/// A driver's step: plan, choose a speed, move along the path.
fn drive(
    car: &mut TrafficCar,
    me: usize,
    vehicles: &[Vehicle],
    network: &Network,
    terrain: &Terrain,
    dt: f32,
) {
    let wheelbase = car.wheels.wheelbase;
    let mass = car.body.mass;
    // The sine of the slope it's on.
    let grade = (car.body.rotation * Vec3::NEG_Z).y;
    let Some(driver) = car.driver.as_mut() else {
        return;
    };
    driver.honker.step(dt);
    let mut path = std::mem::take(&mut driver.path);
    if driver.plan(network) || path.points.is_empty() {
        path.build(network, &driver.route, driver.start, driver.came);
    }
    // Past the corner into the next leg, that leg is the one it's on.
    while let Some(seam) = path.seam.filter(|&seam| driver.along >= seam) {
        let leg = driver.route.pop_front().unwrap();
        driver.came = Some((leg, path.choices[0]));
        driver.start = corner(network, leg, driver.route[0]);
        driver.along -= seam;
        for c in &mut driver.crossings {
            c.entry -= seam;
        }
        driver.indicators = None;
        driver.plan(network);
        path.build(network, &driver.route, driver.start, driver.came);
    }

    // At the end of a route that ends (a one-way road's dead end): gone.
    if driver.along >= path.length()
        && driver.route.len() == 1
        && network.next(driver.route[0]).next().is_none()
        && network.turn_back(driver.route[0]).is_none()
    {
        car.driver = None;
        car.gone = true;
        return;
    }

    // On a carriageway it's in a lane: the one its path is in when it comes on (the merge
    // lane off a ramp); off one, none.
    let choice = path.choices.first().copied().unwrap_or_default();
    if !network.edges[driver.route[0].edge as usize].carriageway {
        driver.lanes = None;
    } else if let Some(lanes) = driver.lanes.as_mut() {
        // Out of a merge lane that closed: in the through lane.
        if lanes.lane < 0 && lanes.change.is_none() && choice != LaneChoice::Right {
            lanes.lane = 0;
        }
    } else {
        let lane = if choice == LaneChoice::Right { -1 } else { 0 };
        driver.lanes = Some(motorway::Lanes::new(lane));
    }
    driver.joining = slip(network, driver.route[0])
        && (driver.route.get(1)).is_some_and(|&next| network.edges[next.edge as usize].carriageway)
        && path.choices.get(1) == Some(&LaneChoice::Right);

    // The narrow part ahead.
    let overhang = vehicles[me].half_length - wheelbase / 2.0;
    driver.narrow = approaching(network, driver, &path, overhang, driver.narrow);
    // The junctions ahead, and where it gives way.
    let mut crossings = std::mem::take(&mut driver.crossings);
    crossings_ahead(network, &driver.route, &path, driver.along, &mut crossings);
    driver.crossings = crossings;
    driver.give = yielding(network, driver, overhang);

    // The fastest it can go here and still slow down in time for every bend and limit
    // ahead.
    let along = driver.along;
    let first = path.at.partition_point(|&a| a <= along);
    let temper = driver.temper;
    let mut allowed = temper.speed * path.limits[first.saturating_sub(1)];
    for k in first..path.points.len() {
        let d = path.at[k] - along;
        if d > LOOKAHEAD {
            break;
        }
        let v = (temper.speed * path.limits[k]).min(temper.bend(path.bends[k]));
        allowed = allowed.min((v * v + 2.0 * temper.braking * d).sqrt());
    }
    // On a carriageway: keeping its lane or changing; merging, where it waits if it must.
    let merge_line = motorway::lanes(
        network,
        driver,
        &path,
        (vehicles, me),
        wheelbase,
        allowed,
        dt,
    );
    let follow = |offset: &dyn Fn(usize) -> f32| {
        ahead(
            &path,
            along,
            (vehicles, me),
            wheelbase,
            offset,
            FOLLOW_RANGE,
        )
    };
    // Passing something: on a line beside the path.
    let offset = driver.overtake.map_or(0.0, |o| o.offset);
    let leader = match driver.lanes {
        // On a carriageway: in its lane, and changing in the one it leaves too.
        Some(lanes) => {
            let [to, from] = lanes.following();
            let mut leader = follow(&|k| motorway::lane_offset(&path, to, k));
            if from != to
                && let Some(other) = follow(&|k| motorway::lane_offset(&path, from, k))
                && leader.is_none_or(|(_, g, _)| other.1 < g)
            {
                leader = Some(other);
            }
            leader
        }
        None => ahead(
            &path,
            along,
            (vehicles, me),
            wheelbase,
            |_| offset,
            FOLLOW_RANGE,
        ),
    };
    let cap = overtaking::overtaking(network, driver, &path, vehicles, me, leader, allowed, dt);
    let allowed = cap.map_or(allowed, |cap| allowed.min(cap));
    let offset = driver.overtake.map_or(0.0, |o| o.offset);
    let leader = if driver.overtake.is_some() {
        ahead(
            &path,
            along,
            (vehicles, me),
            wheelbase,
            |_| offset,
            FOLLOW_RANGE,
        )
    } else {
        leader
    };
    // The car it follows (which, how fast), for honking at.
    let car_ahead = leader.map(|(j, _, speed)| (j, speed));
    let mut leader = leader.map(|(_, gap, speed)| (gap, speed));
    // No passing on the right (above `motorway::V_CRIT`): one slower in the lane to the
    // left is kept a distance to as a leader.
    let v = driver.speed;
    let left_leader = (driver.lanes)
        .filter(|l| l.lane >= 0 && v > motorway::V_CRIT)
        .filter(|l| l.lane < path.beside(along).0.left as i8)
        .and_then(|l| follow(&|k| motorway::lane_offset(&path, l.lane + 1, k)))
        .filter(|&(_, _, speed)| speed < v)
        .map(|(_, gap, speed)| (gap, speed));
    // Held at a narrow part's waiting line: as for a car standing with its back there.
    // Or where it gives way at a junction.
    let lines = [
        driver.narrow.filter(|a| a.held).map(|a| a.to_line),
        driver.give.filter(|g| g.held).map(|g| g.to_line),
        merge_line,
    ];
    let mut by_line = false;
    for to_line in lines.into_iter().flatten() {
        let gap = to_line + STANDSTILL_GAP;
        if leader.is_none_or(|(g, _)| gap < g) {
            leader = Some((gap, 0.0));
            by_line = true;
        }
    }

    // The intelligent driver model. Merging onto the motorway it floors it.
    let merging = driver.lanes.is_some_and(|l| l.merging);
    driver.shifter.floored = merging;
    let mut temper = temper;
    if merging {
        temper.acceleration = temper.acceleration.max(MERGE_ACCELERATION);
    }
    let mut acceleration = temper.acceleration * (1.0 - (v / allowed.max(0.1)).powi(4));
    // Over what's allowed, it brakes enough to get back to it quickly.
    if v > allowed {
        acceleration = acceleration.min((allowed - v) / TRACKING);
    }
    driver.blocked = false;
    let mut behind = 0.0f32;
    if let Some((gap, speed)) = leader {
        let wanted = temper.wanted_gap(v, speed);
        behind = temper.acceleration * (wanted / gap.max(0.1)).powi(2);
        driver.blocked = gap < wanted + QUEUED;
    }
    if let Some((gap, speed)) = left_leader {
        let wanted = temper.wanted_gap(v, speed);
        behind = behind.max(temper.acceleration * (wanted / gap.max(0.1)).powi(2));
    }
    acceleration -= behind;
    // No more than the engine gives in the gear it's in.
    let wanted = acceleration;
    // Made to brake hard for a car, to stand behind one standing for no reason it sees
    // (not queued itself: a player's, a wreck), or held at a give-way line: it may honk.
    let car_ahead = car_ahead.filter(|_| !by_line);
    let behind_standing = v < STANDING
        && driver.blocked
        && car_ahead.is_some_and(|(j, speed)| speed < CRAWLING && !vehicles[j].queued);
    driver.honker.notice(
        &temper,
        (wanted, car_ahead.is_some() || left_leader.is_some()),
        behind_standing,
        driver.give.filter(|g| g.held).map(|g| g.waited),
        v > CRAWLING,
        dt,
    );
    let acceleration = acceleration.min(driver.shifter.most_acceleration(mass, v, grade));
    driver.speed = (v + acceleration.max(-HARDEST_BRAKING) * dt).max(0.0);
    let acceleration = (driver.speed - v) / dt.max(1e-6);
    driver.braking = if driver.speed < STANDING {
        wanted <= 0.0
    } else {
        (driver.shifter).brakes(mass, driver.speed, acceleration, grade)
    };
    (driver.shifter).step(mass, driver.speed, (acceleration, wanted), grade, dt);
    let (front, direction) = driver.front(&path);
    let old = (front - driver.rear).normalize_or(direction);
    driver.along += driver.speed * dt;

    // The front axle on the path (or beside it, passing), the rear dragged after it.
    let (front, direction) = driver.front(&path);
    let rear = front - (front - driver.rear).normalize_or(-direction) * wheelbase;
    let heading = (front - rear).normalize_or(direction);
    driver.rear = rear;
    let yaw_rate = -old.angle_to(heading) / dt.max(1e-6);
    let steer = heading.angle_to(direction);
    // Signalling the turn ahead from a few seconds before it (slowing down for it doesn't
    // switch it off again) until through it.
    let lead = (SIGNAL_TIME * driver.speed).max(SIGNAL_LEAD);
    if driver.indicators.is_none()
        && let Some(seam) = path.seam
        && seam - driver.along <= lead
    {
        let (leg, next) = (driver.route[0], driver.route[1]);
        driver.indicators = Some(signal(network, &path, heading, leg, next));
    }
    let speed = driver.speed;
    let rear = driver.rear;
    driver.path = path;
    car.steer = -steer;
    car.rolled += speed * dt;
    car.place(terrain, front, rear, speed, yaw_rate);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Spawn;

    /// Players near each other share the traffic around them; one far away has their
    /// own.
    #[test]
    fn traffic_is_shared_by_players_near_each_other() {
        let terrain = Terrain::baked();
        let (spawn, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        // Two players 80 m apart, a third on the roads 2 km or more away.
        let network = Network::new(&terrain);
        let far = Spawner::new(&network)
            .spots
            .iter()
            .map(|spot| spot.2)
            .find(|p| p.distance(spawn) > 2000.0 && terrain.inside(p.x, p.y))
            .unwrap();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(terrain)
            .add_plugins(TrafficPlugin);
        let at = |p: Vec2| Transform::from_xyz(p.x, 0.0, p.y);
        for p in [spawn, spawn + Vec2::new(80.0, 0.0), far] {
            app.world_mut().spawn((at(p), Anchor));
        }
        // One car comes or goes per frame.
        for _ in 0..200 {
            app.update();
        }
        let cars: Vec<Vec2> = (app.world_mut())
            .query::<&TrafficCar>()
            .iter(app.world())
            .map(|car| car.body.position.xz())
            .collect();
        let around = |c: Vec2| cars.iter().filter(|p| p.distance(c) <= DESPAWN).count();
        println!(
            "{} cars: {} around the two, {} around the far one",
            cars.len(),
            around(spawn),
            around(far)
        );
        assert!(around(spawn) >= DEFAULT_CARS && around(far) >= DEFAULT_CARS);
        assert!(cars.len() < 3 * DEFAULT_CARS, "the two near players share");
    }

    /// A driver coming up to a car standing in its lane brakes (its brake lamps lit, as
    /// the server sends it) and stands on the brake once stopped; cruising it doesn't.
    #[test]
    fn traffic_lights_its_brake_lamps_braking_for_a_car_ahead() {
        use crate::net::protocol::CarState;
        use crate::net::wire::{decode, encode};
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
        // A long lane near the spawn point, with room for both.
        let &(leg, s, _) = (Spawner::new(&network).spots.iter())
            .filter(|spot| spot.2.distance(center) < 800.0)
            .find(|&&(leg, s, _)| network.lane(leg).length() > s + 150.0)
            .expect("a long lane");
        let world = (&catalogue, &network, &terrain);
        let mut follower = TrafficCar::new(world, 0, 0, leg, s, Temperament::keen(1.0), 7);
        let mut leader = TrafficCar::new(world, 0, 0, leg, s + 120.0, Temperament::keen(1.0), 9);
        crash(&mut leader);
        leader.body.velocity = Vec3::ZERO;
        // Not passing it (as it would, a wreck standing in its lane).
        follower.driver.as_mut().unwrap().rest = f32::INFINITY;
        let looks = FactoryLooks::default().get(&catalogue, 0, 0);
        let lamps = |car: &TrafficCar| car.motion(&looks).lamps;
        let dt = 1.0 / 120.0;
        let (mut braked, mut cruised) = (false, false);
        for step in 0..30 * 120 {
            let vehicles: Vec<Vehicle> = [&follower, &leader]
                .iter()
                .map(|car| car.vehicle(None))
                .collect();
            drive(&mut follower, 0, &vehicles, &network, &terrain, dt);
            let speed = follower.driver.as_ref().unwrap().speed;
            if step < 60 && speed > 5.0 {
                cruised |= !lamps(&follower).braking;
            }
            if speed > 1.0 && lamps(&follower).braking {
                braked = true;
                // As the server sends it.
                let state = CarState {
                    time: 1.0,
                    position: follower.body.position,
                    rotation: follower.body.rotation,
                    velocity: follower.body.velocity,
                    angular_velocity: Vec3::ZERO,
                    motion: follower.motion(&looks),
                    ghost: false,
                    scripted: false,
                    heli: None,
                };
                let sent: CarState = decode(&encode(&state)).unwrap();
                assert!(sent.motion.lamps.braking && !sent.motion.lamps.reversing);
            }
        }
        assert!(cruised, "pulled along without braking at first");
        assert!(braked, "braked coming up to the car ahead");
        let driver = follower.driver.as_ref().unwrap();
        assert!(driver.speed < STANDING, "stopped: {} m/s", driver.speed);
        assert!(lamps(&follower).braking, "stands on the brake");
        assert!(!lamps(&leader).braking, "a wreck has no driver braking");
        assert_eq!(
            lamps(&leader).indicators,
            Lamps::HAZARDS,
            "a wreck's hazards"
        );
        assert_eq!(lamps(&follower).indicators, [false; 2], "going straight on");
    }

    /// Aggressive drivers coming up to a wreck standing in their lane (not passing it)
    /// honk braking for it or standing behind it, about with their temperament's chance
    /// (11 of 20), as the server sends their lamps; the wreck never does.
    #[test]
    fn traffic_honks_at_a_car_standing_in_its_way() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
        let &(leg, s, _) = (Spawner::new(&network).spots.iter())
            .filter(|spot| spot.2.distance(center) < 800.0)
            .find(|&&(leg, s, _)| network.lane(leg).length() > s + 150.0)
            .expect("a long lane");
        let world = (&catalogue, &network, &terrain);
        let looks = FactoryLooks::default().get(&catalogue, 0, 0);
        let dt = 1.0 / 120.0;
        let mut honked = 0;
        let drivers = 20u64;
        for seed in 0..drivers {
            let temper = Temperament::aggressive(0.5, 0.0);
            let mut follower = TrafficCar::new(world, 0, 0, leg, s, temper, 1000 + seed);
            let mut wreck = TrafficCar::new(world, 0, 0, leg, s + 120.0, temper, 7);
            crash(&mut wreck);
            wreck.body.velocity = Vec3::ZERO;
            follower.driver.as_mut().unwrap().rest = f32::INFINITY;
            let mut toots = 0;
            let mut was = false;
            for _ in 0..40 * 120 {
                let vehicles: Vec<Vehicle> = [&follower, &wreck]
                    .iter()
                    .map(|car| car.vehicle(None))
                    .collect();
                drive(&mut follower, 0, &vehicles, &network, &terrain, dt);
                let lamps = follower.motion(&looks).lamps;
                let driver = follower.driver.as_ref().unwrap();
                assert_eq!(lamps.horn, driver.honker.honking());
                if lamps.horn && !was {
                    toots += 1;
                    assert!(driver.braking, "honked braking or standing");
                }
                was = lamps.horn;
                assert!(!wreck.motion(&looks).lamps.horn, "a wreck doesn't honk");
            }
            // At most a hard stop's honk and a wait's (twice each).
            assert!(toots <= 4, "{toots} toots");
            honked += u64::from(toots > 0);
        }
        println!("{honked} of {drivers} aggressive drivers honked");
        assert!(honked >= drivers / 3, "{honked}");
    }

    /// Drivers alone on the map's roads signal a turn at a junction on the side they turn
    /// to, from a few seconds before it until through it, and don't going straight on.
    #[test]
    fn traffic_signals_its_turns() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let looks = FactoryLooks::default().get(&catalogue, 0, 0);
        let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
        let spots: Vec<_> = (Spawner::new(&network).spots.into_iter())
            .filter(|spot| spot.2.distance(center) < 600.0)
            .step_by(7)
            .take(14)
            .collect();
        let dt = 1.0 / 60.0;
        let (mut left, mut right, mut straight, mut stubs) = (0, 0, 0, 0);
        for (n, &(leg, s, _)) in spots.iter().enumerate() {
            let world = (&catalogue, &network, &terrain);
            let mut car =
                TrafficCar::new(world, 0, 0, leg, s, Temperament::keen(1.0), 11 + n as u64);
            // What it showed coming up to the junction ahead, and the way it pointed then.
            let mut approach: Option<([bool; 2], Vec3, Vec3)> = None;
            for _ in 0..60 * 60 {
                let vehicles = [car.vehicle(None)];
                let before = (car.driver.as_ref()).map(|d| (d.route[0], d.route.get(1).copied()));
                drive(&mut car, 0, &vehicles, &network, &terrain, dt);
                let shown = car.motion(&looks).lamps.indicators;
                let Some(driver) = car.driver.as_ref() else {
                    break;
                };
                let (forward, right_of) =
                    (car.body.rotation * Vec3::NEG_Z, car.body.rotation * Vec3::X);
                let (leg, next) = before.unwrap();
                // Through the corner (not one it started in): did it turn the way it
                // signalled?
                if driver.route[0] != leg
                    && let Some((signalled, was, side)) = approach.take()
                {
                    let turned = forward.dot(side).atan2(forward.dot(was));
                    let u_turn = next.is_some_and(|next| next.edge == leg.edge);
                    let choice = network.next(leg).nth(1).is_some();
                    // A short lane between two close junctions (on it, or into it): the turn
                    // is judged by where it leads, beyond what's measured here.
                    let stub = |leg: Leg| network.lane(leg).length() < 2.0 * CORNER + SIGNAL_CHORD;
                    if stub(leg) || next.is_some_and(stub) {
                        stubs += 1;
                        continue;
                    }
                    match signalled {
                        [true, false] if u_turn => left += 1,
                        [true, false] => {
                            assert!(turned < -0.2, "signalled left, turned {turned} rad");
                            left += 1;
                        }
                        [false, true] => {
                            assert!(turned > 0.2, "signalled right, turned {turned} rad");
                            right += 1;
                        }
                        [false, false] if choice => {
                            assert!(turned.abs() < 0.9, "no signal, turned {turned} rad");
                            straight += 1;
                        }
                        [false, false] => {}
                        _ => panic!("hazards from a driver"),
                    }
                }
                let lead = (SIGNAL_TIME * driver.speed).max(SIGNAL_LEAD);
                let to_go = driver
                    .path
                    .seam
                    .map_or(f32::INFINITY, |seam| seam - driver.along);
                if to_go > lead && approach.is_none() {
                    assert_eq!(shown, [false; 2], "{to_go} m before the corner");
                } else if to_go <= lead || approach.is_some() {
                    let (signalled, ..) = *approach.get_or_insert((shown, forward, right_of));
                    assert_eq!(shown, signalled, "the same signal all the way");
                }
            }
        }
        println!("{left} left, {right} right, {straight} straight on, {stubs} by stubs");
        assert!(left > 5 && right > 5 && straight > 5);
    }

    /// Drivers on the map's roads for a minute: they keep moving, stay near the limits
    /// and seldom run into each other (only at junctions).
    #[test]
    fn drivers_follow_the_roads() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let spawner = Spawner::new(&network);
        let mut rng = Rng(12345);
        let mut cars: Vec<TrafficCar> = Vec::new();
        // Thirty cars on the roads near the spawn point.
        let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
        let mut spots: Vec<_> = spawner
            .spots
            .iter()
            .filter(|spot| spot.2.distance(center) < 600.0)
            .collect();
        for i in (1..spots.len()).rev() {
            spots.swap(i, (rng.next() * i as f32) as usize);
        }
        for &&(leg, s, p) in &spots {
            if cars.len() == 30 {
                break;
            }
            if cars
                .iter()
                .all(|car| car.body.position.xz().distance(p) > SPAWN_GAP)
            {
                let catalogue = crate::catalogue::builtin();
                let mut chassis = rng.pick(catalogue.chassis.iter().map(|c| c.traffic));
                // Every fifth the rarest chassis, so the rare ones are driven too.
                if cars.len() % 5 == 4 {
                    chassis = (0..catalogue.chassis.len())
                        .min_by(|&a, &b| {
                            let traffic = |c: usize| catalogue.chassis[c].traffic;
                            traffic(a).total_cmp(&traffic(b))
                        })
                        .unwrap();
                }
                let temper = Temperament::roll(&mut rng);
                let world = (&catalogue, &network, &terrain);
                cars.push(TrafficCar::new(world, chassis, 0, leg, s, temper, rng.0));
            }
        }
        let dt = 1.0 / 120.0;
        let mut contacts = Vec::new();
        let mut travelled = 0.0;
        let mut too_fast = 0;
        let start = std::time::Instant::now();
        for _ in 0..60 * 120 {
            let vehicles: Vec<Vehicle> = cars.iter().map(|car| car.vehicle(None)).collect();
            for (i, car) in cars.iter_mut().enumerate() {
                if car.driver.is_some() {
                    drive(car, i, &vehicles, &network, &terrain, dt);
                    let Some(driver) = car.driver.as_ref() else {
                        continue;
                    };
                    travelled += driver.speed * dt;
                    let limit = network.limit(driver.route[0], driver.start + driver.along);
                    if driver.speed > driver.temper.speed * limit * 1.05 + 0.5 {
                        too_fast += 1;
                    }
                } else if !car.gone {
                    tumble(car, &terrain, &mut contacts, dt);
                }
            }
            for i in 0..cars.len() {
                for j in i + 1..cars.len() {
                    let (a, b) = cars.split_at_mut(j);
                    let (a, b) = (&mut a[i], &mut b[0]);
                    if let Some(contact) = a.placed_hull().contact(&b.placed_hull()) {
                        crash(a);
                        crash(b);
                        collision::resolve(
                            &mut a.body,
                            Some(&mut b.body),
                            &[contact],
                            OBSTACLE,
                            dt,
                        );
                    }
                }
            }
        }
        let crashed = cars.iter().filter(|car| car.crashed).count();
        let average = travelled / (60.0 * cars.len() as f32);
        println!(
            "{} cars, {crashed} crashed, average {:.0} km/h, {too_fast} steps too fast, {:?} per step",
            cars.len(),
            average * 3.6,
            start.elapsed() / (60 * 120)
        );
        assert_eq!(cars.len(), 30);
        assert!(average > 6.0, "average {average} m/s");
        assert_eq!(too_fast, 0);
        assert!(crashed <= 8, "{crashed} crashed");
        // Each driver's front axle is on its lane.
        for car in cars.iter().filter(|car| car.driver.is_some()) {
            let driver = car.driver.as_ref().unwrap();
            let mut path = Path::default();
            path.build(&network, &driver.route, driver.start, None);
            let (front, _) = driver.front(&path);
            let forward = car.body.rotation * Vec3::NEG_Z;
            let axle =
                car.body.position.xz() + forward.xz().normalize() * car.wheels.wheelbase / 2.0;
            assert!(axle.distance(front) < 0.3, "{axle} {front}");
        }
    }

    /// About `AGGRESSIVE` of the drivers are aggressive; one alone on a long straight
    /// goes faster than a calm one and pulls away quicker.
    #[test]
    fn aggressive_drivers_go_faster() {
        let mut rng = Rng(0x1234_5678_9abc_def1);
        let rolled: Vec<Temperament> = (0..2000).map(|_| Temperament::roll(&mut rng)).collect();
        let aggressive = rolled.iter().filter(|t| t.aggressive).count() as f32 / 2000.0;
        assert!(
            (aggressive - AGGRESSIVE).abs() < 0.03,
            "{aggressive} aggressive"
        );
        assert!(
            rolled
                .iter()
                .all(|t| t.speed >= KEEN.0 && t.speed <= AGGRESSIVE_SPEED.1)
        );
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
        let &(leg, s, _) = (Spawner::new(&network).spots.iter())
            .filter(|spot| spot.2.distance(center) < 3000.0)
            .find(|&&(leg, s, _)| {
                network.lane(leg).length() > s + 400.0 && network.limit(leg, s) > 20.0
            })
            .expect("a long fast lane");
        // From a standstill: the fastest each went, and how far each got in 10 s.
        let run = |temper: Temperament| {
            let mut car = TrafficCar::new(world, 0, 0, leg, s, temper, 3);
            let driver = car.driver.as_mut().unwrap();
            driver.speed = 0.0;
            driver.shifter.cruise(0.0);
            let (mut fastest, mut went) = (0.0f32, 0.0);
            let dt = 1.0 / 60.0;
            for step in 0..20 * 60 {
                let vehicles = [car.vehicle(None)];
                drive(&mut car, 0, &vehicles, &network, &terrain, dt);
                let speed = car.driver.as_ref().unwrap().speed;
                fastest = fastest.max(speed);
                if step < 10 * 60 {
                    went += speed * dt;
                }
            }
            (fastest, went)
        };
        let calm = run(Temperament::keen(KEEN.0));
        let wild = run(Temperament::aggressive(0.5, 0.0));
        println!(
            "{:.0} % aggressive; calm {:.0} km/h, {:.0} m in 10 s; aggressive {:.0} km/h, {:.0} m",
            aggressive * 100.0,
            calm.0 * 3.6,
            calm.1,
            wild.0 * 3.6,
            wild.1
        );
        assert!(wild.0 > 1.2 * calm.0, "faster");
        assert!(wild.1 > 1.2 * calm.1, "pulls away quicker");
    }

    /// A turn pocket the lane opens on over a taper (as on the B 279): the leg with the
    /// taper, the pocket's leg (its left-turn lane open all along, at least 40 m), and
    /// from its end the way to the left and the way straight on.
    fn a_pocket(network: &Network) -> [Leg; 4] {
        let start = |leg: Leg| network.edges[leg.edge as usize].ends[usize::from(!leg.forward)];
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
        for pocket in legs {
            let Some(turn) = network.turn_lane(pocket, LaneChoice::Left) else {
                continue;
            };
            let lane = network.lane(pocket);
            let node = start(pocket);
            let edges = &network.nodes[node as usize].edges;
            if lane.length() < 40.0
                || turn.points[0].distance(lane.points[0]) < 2.0
                || edges.len() != 2
            {
                continue;
            }
            let edge = edges.iter().copied().find(|&e| e != pocket.edge).unwrap();
            let before = Leg {
                edge,
                forward: network.edges[edge as usize].ends[1] == node,
            };
            let Some(taper) = network.turn_lane(before, LaneChoice::Left) else {
                continue;
            };
            let through = network.lane(before);
            if through.length() < 80.0 || taper.points[0].distance(through.points[0]) > 0.01 {
                continue;
            }
            let ways: Vec<Leg> = network.next(pocket).collect();
            let long = |leg: &&Leg| network.lane(**leg).length() > 30.0;
            let side = |c| {
                ways.iter()
                    .filter(long)
                    .find(|&&way| turn_side(network, &[pocket, way]) == c)
            };
            // The road goes on 400 m past the pocket (not into the network's end short of
            // the map's edge, where drivers brake to stop).
            let goes_on = |mut leg: Leg| {
                let mut length = 0.0;
                while length < 400.0 {
                    length += network.lane(leg).length();
                    match network.next(leg).next() {
                        Some(next) => leg = next,
                        None => return length >= 400.0,
                    }
                }
                true
            };
            if let (Some(&left), Some(&straight)) = (side(Some(LaneChoice::Left)), side(None))
                && goes_on(straight)
            {
                return [before, pocket, left, straight];
            }
        }
        panic!("no pocket with a taper");
    }

    /// A driver whose front axle is `s` along the first leg of `route` (planned on from
    /// there).
    fn on_route(
        world: (&Shared, &Network, &Terrain),
        route: &[Leg],
        s: f32,
        seed: u64,
    ) -> TrafficCar {
        let (_, network, terrain) = world;
        let mut car = TrafficCar::new(world, 0, 0, route[0], s, Temperament::keen(1.0), seed);
        let wheelbase = car.wheels.wheelbase;
        let driver = car.driver.as_mut().unwrap();
        driver.route = route.iter().copied().collect();
        driver.plan(network);
        driver
            .path
            .build(network, &driver.route, driver.start, None);
        let (front, direction) = driver.path.point(0.0);
        driver.rear = front - direction * wheelbase;
        let (rear, speed) = (driver.rear, driver.speed);
        car.place(terrain, front, rear, speed, 0.0);
        car
    }

    /// Where a point is across a leg's road: how far along the road and right of its
    /// centreline (as seen driving the leg).
    fn across(terrain: &Terrain, network: &Network, leg: Leg, p: Vec2) -> (f32, f32) {
        let edge = &network.edges[leg.edge as usize];
        let road = &terrain.roads[edge.road as usize];
        let mut best = (f32::INFINITY, 0.0, 0.0);
        for i in 0..road.points.len() - 1 {
            let (a, b) = (road.points[i], road.points[i + 1]);
            let d = b - a;
            if d.length_squared() < 1e-9 {
                continue;
            }
            let t = ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            let q = a + d * t;
            if q.distance(p) < best.0 {
                let right = d.normalize().perp_dot(p - a);
                best = (q.distance(p), road.along[i] + t * d.length(), right);
            }
        }
        let sign = if leg.forward { 1.0 } else { -1.0 };
        (best.1, sign * best.2)
    }

    /// The middle of a leg's road's lane (the through lane, or the turn lane to the left)
    /// `along` the road, right of the centreline as seen driving the leg, and its width
    /// (the lane layout).
    fn layout_lane(
        (terrain, network, layouts): (&Terrain, &Network, &crate::lanes::Layouts),
        leg: Leg,
        along: f32,
        left: bool,
    ) -> (f32, f32) {
        use crate::lanes::{Way, turn_only};
        let r = network.edges[leg.edge as usize].road as usize;
        let layout = layouts.get(r);
        let way = if leg.forward {
            Way::Forward
        } else {
            Way::Backward
        };
        let list = layout.driving(way);
        let only = |k: &&usize| turn_only(&layout.lanes[**k].lane);
        let k = if left {
            *list.iter().find(only).unwrap()
        } else {
            *list.iter().rev().find(|k| !only(k)).unwrap()
        };
        let sign = if leg.forward { 1.0 } else { -1.0 };
        let lane = layout.section(&terrain.roads[r], along).lanes[k];
        (sign * lane.middle, lane.width)
    }

    /// What a driver did in a step: the leg it's on, how far along that leg's lane, its
    /// front axle, its speed and its indicators.
    type Seen = (Leg, f32, Vec2, f32, [bool; 2]);

    /// Drives `car` alone (or with `others` standing about) until `done`, what it did
    /// each step.
    fn drive_along(
        world: (&Shared, &Network, &Terrain),
        car: &mut TrafficCar,
        others: &[&TrafficCar],
        mut done: impl FnMut(&TrafficCar) -> bool,
    ) -> Vec<Seen> {
        let (catalogue, network, terrain) = world;
        let looks = FactoryLooks::default().get(catalogue, 0, 0);
        let dt = 1.0 / 60.0;
        let mut seen = Vec::new();
        for _ in 0..90 * 60 {
            let vehicles: Vec<Vehicle> = (std::iter::once(&*car).chain(others.iter().copied()))
                .map(|car| car.vehicle(None))
                .collect();
            drive(car, 0, &vehicles, network, terrain, dt);
            let Some(driver) = car.driver.as_ref() else {
                break;
            };
            for other in others {
                assert!(
                    car.placed_hull().contact(&other.placed_hull()).is_none(),
                    "ran into a car"
                );
            }
            let (front, _) = driver.path.point(driver.along);
            let s = driver.start + driver.along;
            let indicators = car.motion(&looks).lamps.indicators;
            seen.push((driver.route[0], s, front, driver.speed, indicators));
            if done(car) {
                break;
            }
        }
        seen
    }

    /// The Baunach bridge's single-lane legs, in order, with at least 100 m of legs before
    /// and after them on the wider road either side.
    fn the_baunach_bridge(terrain: &Terrain, network: &Network) -> Vec<Leg> {
        let frame = terrain.frame.expect("Gerach has its frame");
        let (x, z) = frame.to_local(49.98847, 10.85255);
        let spot = Vec2::new(x as f32, z as f32);
        let near = |e: usize| {
            let lane = &network.edges[e].lanes[0];
            (lane.points.iter())
                .map(|p| p.distance(spot))
                .fold(f32::INFINITY, f32::min)
        };
        let first = (0..network.edges.len())
            .filter(|&e| network.edges[e].single)
            .min_by(|&a, &b| near(a).total_cmp(&near(b)))
            .expect("single-lane edges");
        assert!(near(first) < 40.0, "the bridge is single-lane");
        let single = |leg: Leg| network.edges[leg.edge as usize].single;
        // On from `leg` through the single-lane legs, to the wider road's leg beyond.
        let on = |mut leg: Leg| {
            let mut legs = Vec::new();
            loop {
                let ways: Vec<Leg> = network.next(leg).collect();
                assert_eq!(ways.len(), 1, "a joint, no junction");
                leg = ways[0];
                legs.push(leg);
                if !single(leg) {
                    return legs;
                }
            }
        };
        let mut route: Vec<Leg> = on(Leg {
            edge: first as u32,
            forward: false,
        })
        .into_iter()
        .map(|leg| Leg {
            edge: leg.edge,
            forward: !leg.forward,
        })
        .rev()
        .collect();
        route.push(Leg {
            edge: first as u32,
            forward: true,
        });
        route.extend(on(*route.last().unwrap()));
        let back = |leg: Leg| Leg {
            edge: leg.edge,
            forward: !leg.forward,
        };
        let length = |legs: &[Leg]| -> f32 { legs.iter().map(|&l| network.lane(l).length()).sum() };
        let mut before = length(&route[..1]);
        while before < 100.0 {
            let way = back(
                network
                    .next(back(route[0]))
                    .next()
                    .expect("the road goes on"),
            );
            before += network.lane(way).length();
            route.insert(0, way);
        }
        let mut after = 0.0;
        while after < 100.0 {
            let way = network
                .next(*route.last().unwrap())
                .next()
                .expect("the road goes on");
            after += network.lane(way).length();
            route.push(way);
        }
        route
    }

    /// A driver crosses the Baunach bridge (single-lane, a pinch point of a wider road):
    /// its lane runs into the middle before the bridge without a kink or braking for it,
    /// it drives on the centreline over the bridge and back out into its lane beyond.
    #[test]
    fn a_driver_crosses_the_baunach_bridge() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let route = the_baunach_bridge(&terrain, &network);
        let after = *route.last().unwrap();
        let mut car = on_route(world, &route, 0.0, 3);
        let seen = drive_along(world, &mut car, &[], |car| {
            car.driver.as_ref().unwrap().route[0] == after
        });
        assert_eq!(seen.last().unwrap().0, after, "got over the bridge");
        let single = |leg: Leg| network.edges[leg.edge as usize].single;
        // The bridge and the legs either side of it.
        let first = route.iter().position(|&leg| single(leg)).unwrap();
        let last_single = route.iter().rposition(|&leg| single(leg)).unwrap();
        let near = &route[first - 1..=last_single + 1];
        let (mut off_middle, mut kink, mut slowest, mut last) =
            (0.0f32, 0.0f32, f32::INFINITY, None::<(Leg, f32)>);
        let (mut on_bridge, mut widest) = (0, 0.0f32);
        for &(leg, s, front, speed, _) in seen.iter().filter(|seen| near.contains(&seen.0)) {
            let (_, right) = across(&terrain, &network, leg, front);
            slowest = slowest.min(speed);
            // Not in the corners at the joints.
            let length = network.lane(leg).length();
            if s < CORNER + 2.0 || s > length - CORNER - 2.0 {
                last = None;
                continue;
            }
            if let Some((was, r)) = last
                && was == leg
            {
                kink = kink.max((right - r).abs());
            }
            last = Some((leg, right));
            if single(leg) {
                off_middle = off_middle.max(right.abs());
                on_bridge += 1;
            }
        }
        // In its lane on the wider road (before the merge).
        for &(leg, _, front, _, _) in seen.iter().filter(|seen| !single(seen.0)) {
            widest = widest.max(across(&terrain, &network, leg, front).1);
        }
        println!(
            "{} legs; {on_bridge} steps on the single lane, {off_middle:.3} m off its middle at \
             worst; {widest:.2} m right of the centreline beside it, {kink:.3} m sideways a \
             step at most, slowest {:.0} km/h",
            route.len(),
            slowest * 3.6
        );
        assert!(on_bridge > 60);
        assert!(
            off_middle < 0.2,
            "{off_middle} m off the single lane's middle"
        );
        assert!(widest > 1.4, "in its lane on the wider road: {widest} m");
        assert!(kink < 0.05, "{kink} m sideways in a step");
        assert!(slowest > 5.0, "slowed to {slowest} m/s");
    }

    /// How a driver got through the Baunach bridge (`cross`): from which side (0 the
    /// route's way, 1 back), when it came, went in and came out (s), how long it was held
    /// at the waiting line (s), and how far from the line its front bumper stood held (m).
    #[derive(Debug, Default, Clone)]
    struct Crossing {
        side: usize,
        came: f32,
        went_in: Option<f32>,
        came_out: Option<f32>,
        held: f32,
        stood: Option<f32>,
    }

    /// Drivers coming to the Baunach bridge from both sides (`arrivals`: when, from which
    /// side; each starts at the start of its side's route, once no car is within 20 m of
    /// it), with a player's car standing in the middle of the bridge until `player` (s),
    /// stepped as `step` does (who goes in, `admit`, then each driver) until all are
    /// through (each goes 3 s after it's out) or `until` (s). No car touches another or the
    /// player's. How each got through.
    fn cross(arrivals: &[(f32, usize)], player: f32, until: f32) -> Vec<Crossing> {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let there = the_baunach_bridge(&terrain, &network);
        let back: Vec<Leg> = (there.iter().rev())
            .map(|leg| Leg {
                edge: leg.edge,
                forward: !leg.forward,
            })
            .collect();
        let routes = [there, back];
        let single = |leg: Leg| network.edges[leg.edge as usize].single;
        // The player's car, in the middle of the bridge.
        let visitor = {
            let middle: Vec<Leg> = routes[0].iter().copied().filter(|&l| single(l)).collect();
            let lane = network.lane(middle[middle.len() / 2]);
            let (p, d) = (
                lane.point(lane.length() / 2.0),
                lane.direction(lane.length() / 2.0),
            );
            let mut car = TrafficCar::parked(&catalogue, 0, 0);
            let half = car.wheels.wheelbase / 2.0;
            car.body.position.y = f32::INFINITY;
            car.place(&terrain, p + d * half, p - d * half, 0.0, 0.0);
            Visitor {
                body: car.body.clone(),
                hull: car.hull,
                horn: false,
            }
        };
        let dt = 1.0 / 30.0;
        let (mut cars, mut who): (Vec<TrafficCar>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut crossings: Vec<Crossing> = Vec::new();
        let mut waiting: Vec<(f32, usize)> = arrivals.to_vec();
        let mut time = 0.0;
        while time < until && !(waiting.is_empty() && cars.is_empty()) {
            // New drivers where there's room.
            waiting.retain(|&(when, side)| {
                if when > time {
                    return true;
                }
                let start = network.lane(routes[side][0]).point(0.0);
                if cars
                    .iter()
                    .any(|c| c.body.position.xz().distance(start) < 20.0)
                {
                    return true;
                }
                let mut car = on_route(world, &routes[side], 0.0, 17 + crossings.len() as u64);
                car.id = crossings.len() as u32 + 1;
                cars.push(car);
                who.push(crossings.len());
                crossings.push(Crossing {
                    side,
                    came: time,
                    ..Default::default()
                });
                false
            });
            let visitors: Vec<&Visitor> = (time < player).then_some(&visitor).into_iter().collect();
            let vehicles: Vec<Vehicle> = (cars.iter())
                .map(|car| car.vehicle(None))
                .chain(visitors.iter().map(|v| Vehicle::of(&v.body, &v.hull, None)))
                .collect();
            let at: Vec<(Vec2, Realm)> = (visitors.iter())
                .map(|v| (v.body.position.xz(), Realm::NORMAL))
                .collect();
            let mut refs: Vec<(&mut TrafficCar, Realm)> =
                cars.iter_mut().map(|car| (car, Realm::NORMAL)).collect();
            admit(&network, &mut refs, &at, dt);
            for (i, car) in cars.iter_mut().enumerate() {
                drive(car, i, &vehicles, &network, &terrain, dt);
            }
            time += dt;
            for i in 0..cars.len() {
                for j in i + 1..cars.len() {
                    let state = |car: &TrafficCar| {
                        let d = car.driver.as_ref().unwrap();
                        format!(
                            "at {:.1} going {:.1} m/s on {:?}, {:?}",
                            car.body.position.xz(),
                            d.speed,
                            d.route[0],
                            d.narrow
                        )
                    };
                    assert!(
                        cars[i]
                            .placed_hull()
                            .contact(&cars[j].placed_hull())
                            .is_none(),
                        "drivers {:?} ({}) and {:?} ({}) touched at {time:.1} s",
                        crossings[who[i]],
                        state(&cars[i]),
                        crossings[who[j]],
                        state(&cars[j]),
                    );
                }
                for v in &visitors {
                    let hull = v.hull.placed(v.body.position, v.body.rotation);
                    assert!(
                        cars[i].placed_hull().contact(&hull).is_none(),
                        "ran into the player's car"
                    );
                }
            }
            // What each did.
            let mut done = Vec::new();
            for (i, car) in cars.iter().enumerate() {
                let seen = &mut crossings[who[i]];
                let driver = car.driver.as_ref().expect("still driving");
                if let Some(approach) = driver.narrow.filter(|a| a.held) {
                    seen.held += dt;
                    if driver.speed < STANDING {
                        seen.stood = Some(approach.to_line);
                    }
                }
                let inside = single(driver.route[0]);
                if inside && seen.went_in.is_none() {
                    seen.went_in = Some(time);
                }
                if !inside && seen.went_in.is_some() && seen.came_out.is_none() {
                    seen.came_out = Some(time);
                }
                // Gone on a little way (not into the sharp corners at the junctions
                // farther on, where two cars passing at a crawl may touch).
                if seen.came_out.is_some_and(|out| time - out > 3.0)
                    || driver.route[0] == *routes[seen.side].last().unwrap()
                {
                    done.push(i);
                }
            }
            for &i in done.iter().rev() {
                cars.remove(i);
                who.remove(i);
            }
        }
        for seen in &crossings {
            println!("{seen:?}");
        }
        crossings
    }

    /// Whether a driver was held for a while, standing at its waiting line if it stopped
    /// (it may have crept up to it slowly enough not to), or else (`stopped`) standing there.
    fn waited_at_the_line(seen: &Crossing, stopped: bool) -> bool {
        let at_line = |d: f32| (-COMMITTED..1.5).contains(&d);
        seen.held > 1.0
            && if stopped {
                seen.stood.is_some_and(at_line)
            } else {
                seen.stood.is_none_or(at_line)
            }
    }

    /// Two drivers coming to the Baunach bridge from both ends at once: one waits at its
    /// line while the other crosses, then goes; no standoff on the bridge.
    #[test]
    fn two_drivers_take_turns_at_the_baunach_bridge() {
        let seen = cross(&[(0.0, 0), (0.0, 1)], 0.0, 120.0);
        assert!(
            seen.iter().all(|s| s.came_out.is_some()),
            "both got through"
        );
        let (waited, went): (Vec<_>, Vec<_>) = seen.iter().partition(|s| s.held > 0.0);
        let ([waited], [went]) = (&waited[..], &went[..]) else {
            panic!("one waited, the other didn't");
        };
        assert!(waited_at_the_line(waited, false));
        assert!(waited.went_in.unwrap() >= went.came_out.unwrap());
    }

    /// Three drivers following each other to the Baunach bridge all go in; one coming the
    /// other way after them waits until the last is out.
    #[test]
    fn a_convoy_follows_in_at_the_baunach_bridge() {
        let seen = cross(&[(0.0, 0), (3.0, 0), (6.0, 0), (12.0, 1)], 0.0, 120.0);
        assert!(seen.iter().all(|s| s.came_out.is_some()), "all got through");
        let (convoy, other): (Vec<_>, Vec<_>) = seen.iter().partition(|s| s.side == 0);
        assert!(convoy.iter().all(|s| s.held == 0.0), "the convoy went in");
        let last_out = convoy
            .iter()
            .map(|s| s.came_out.unwrap())
            .fold(0.0, f32::max);
        assert!(waited_at_the_line(other[0], false));
        assert!(other[0].went_in.unwrap() >= last_out);
    }

    /// A stream of drivers to the Baunach bridge from one side and one coming the other
    /// way: once it waits, the stream's later drivers wait for it; it goes when those let
    /// in before it are out, then the stream goes on.
    #[test]
    fn the_sides_take_turns_at_the_baunach_bridge() {
        let mut arrivals: Vec<(f32, usize)> = (0..14).map(|k| (3.0 * k as f32, 0)).collect();
        arrivals.insert(3, (8.0, 1));
        let seen = cross(&arrivals, 0.0, 180.0);
        assert!(seen.iter().all(|s| s.came_out.is_some()), "all got through");
        let other = seen.iter().find(|s| s.side == 1).unwrap();
        let stream: Vec<&Crossing> = seen.iter().filter(|s| s.side == 0).collect();
        assert!(waited_at_the_line(other, false));
        let (before, after): (Vec<&&Crossing>, Vec<&&Crossing>) =
            (stream.iter()).partition(|s| s.went_in.unwrap() < other.went_in.unwrap());
        println!(
            "{} of the stream before it, {} after; it waited {:.1} s",
            before.len(),
            after.len(),
            other.held
        );
        assert!(!before.is_empty() && after.len() >= 5, "it got a turn");
        for s in &before {
            assert!(s.came_out.unwrap() <= other.went_in.unwrap());
        }
        for s in &after {
            assert!(s.went_in.unwrap() >= other.came_out.unwrap());
        }
        assert!(
            waited_at_the_line(after[0], true),
            "the stream waited for it"
        );
    }

    /// A player's car standing on the Baunach bridge (pointing the way traffic goes) holds
    /// a driver at the waiting line, not behind it on the bridge; once it's gone, the
    /// driver crosses.
    #[test]
    fn a_players_car_on_the_baunach_bridge_holds_traffic_at_the_line() {
        let seen = cross(&[(0.0, 0)], 40.0, 120.0);
        let [seen] = &seen[..] else { unreachable!() };
        assert!(waited_at_the_line(seen, true));
        assert!(seen.held > 15.0, "held while the player's car was there");
        assert!(seen.went_in.unwrap() >= 40.0);
        assert!(seen.came_out.is_some(), "crossed once it was gone");
    }

    /// Drivers coming to the Baunach bridge from both sides for four minutes (each side
    /// one every 15–45 s): every one gets through, none waits long. (Coming more often the
    /// sides take turns car by car, about 15 s a car, and the queues grow.)
    #[test]
    fn nobody_waits_for_good_at_the_baunach_bridge() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut arrivals = Vec::new();
        for side in [0, 1] {
            let mut time = rng.range((0.0, 10.0));
            while time < 240.0 {
                arrivals.push((time, side));
                time += rng.range((15.0, 45.0));
            }
        }
        arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let seen = cross(&arrivals, 0.0, 400.0);
        let longest = seen.iter().map(|s| s.held).fold(0.0, f32::max);
        let through = (seen.iter())
            .map(|s| s.came_out.unwrap_or(f32::INFINITY) - s.came)
            .fold(0.0, f32::max);
        let waited = seen.iter().filter(|s| s.held > 0.0).count();
        println!(
            "{} drivers, {waited} waited, the longest {longest:.1} s; the slowest through in \
             {through:.1} s",
            seen.len()
        );
        assert_eq!(seen.len(), arrivals.len(), "all came");
        assert!(seen.iter().all(|s| s.came_out.is_some()), "all got through");
        assert!(waited > 3, "they met");
        assert!(longest < 60.0, "{longest} s");
    }

    /// Going straight on through a turn pocket, a driver stays in the through lane: its
    /// front axle where the lane layout has the lane's middle, all along the taper (the
    /// lane shifting outward as the turn lane opens) and the pocket, without a kink.
    #[test]
    fn through_drivers_keep_to_the_through_lane_in_a_pocket() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let [before, pocket, _, straight] = a_pocket(&network);
        let s = network.lane(before).length() - 70.0;
        let mut car = on_route(world, &[before, pocket, straight], s, 3);
        let seen = drive_along(world, &mut car, &[], |car| {
            car.driver.as_ref().unwrap().route[0] == straight
        });
        let pocket_length = network.lane(pocket).length();
        let layouts = crate::lanes::Layouts::new(&terrain);
        let half_width = car.hull.half.x;
        let (mut worst, mut kink, mut slowest, mut checked) = (0.0f32, 0.0f32, f32::INFINITY, 0);
        let mut room = f32::INFINITY;
        let (mut shift, mut last, mut first) = (0.0f32, None::<f32>, None);
        for &(leg, s, front, speed, _) in &seen {
            if leg != before && leg != pocket {
                continue;
            }
            // Not in the corners at the joint and at the junction.
            if s > network.lane(leg).length() - CORNER - 2.0 {
                last = None;
                continue;
            }
            let (along, right) = across(&terrain, &network, leg, front);
            let (wanted, width) = layout_lane((&terrain, &network, &layouts), leg, along, false);
            worst = worst.max((right - wanted).abs());
            room = room.min(width / 2.0 - half_width - (right - wanted).abs());
            if let Some(last) = last {
                kink = kink.max((right - last).abs());
            }
            shift = shift.max((right - *first.get_or_insert(right)).abs());
            last = Some(right);
            slowest = slowest.min(speed);
            checked += 1;
        }
        println!(
            "pocket {:.0} m at {}: {checked} steps, {worst:.3} m off the lane's middle at worst \
             ({room:.2} m inside its lines), {kink:.3} m sideways a step at most, shifted \
             {shift:.2} m, slowest {:.0} km/h",
            pocket_length,
            network.lane(pocket).points[0],
            slowest * 3.6
        );
        assert!(checked > 100);
        assert!(
            shift > 0.5,
            "the through lane shifts outward with the pocket"
        );
        assert!(worst < 0.4 && room > 0.3, "{worst} m off the through lane");
        assert!(kink < 0.05, "{kink} m sideways in a step");
        assert!(
            slowest > 20.0,
            "slowed to {slowest} m/s for the lane's shift"
        );
    }

    /// A driver turning left at the pocket's junction moves over into the turn lane as it
    /// opens (smoothly) and is in its middle coming up to the junction, signalling left.
    #[test]
    fn left_turners_take_the_turn_lane() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let [before, pocket, left, _] = a_pocket(&network);
        let layouts = crate::lanes::Layouts::new(&terrain);
        let s = network.lane(before).length() - 70.0;
        let mut car = on_route(world, &[before, pocket, left], s, 5);
        let seen = drive_along(world, &mut car, &[], |car| {
            car.driver.as_ref().unwrap().route[0] == left
        });
        let (mut worst, mut kink, mut near, mut last, mut signalled) =
            (0.0f32, 0.0f32, 0, None::<f32>, false);
        for &(leg, s, front, _, indicators) in &seen {
            if leg != before && leg != pocket {
                continue;
            }
            // Not in the corners at the joint and at the junction.
            let to_go = network.lane_in(leg, LaneChoice::Left).length() - s;
            if to_go < CORNER + 2.0 {
                last = None;
                continue;
            }
            let (along, right) = across(&terrain, &network, leg, front);
            if let Some(last) = last {
                kink = kink.max((right - last).abs());
            }
            last = Some(right);
            if leg == pocket && to_go < CORNER + 20.0 {
                let (wanted, _) = layout_lane((&terrain, &network, &layouts), leg, along, true);
                worst = worst.max((right - wanted).abs());
                near += 1;
                signalled |= indicators == [true, false];
            }
        }
        println!(
            "{near} steps near the junction, {worst:.3} m off the turn lane's middle, {kink:.3} m a step"
        );
        assert!(near > 10);
        assert!(worst < 0.15, "{worst} m off the turn lane");
        assert!(kink < 0.05, "{kink} m sideways in a step");
        assert!(signalled, "signals left");
    }

    /// Drivers set off on the motorway's carriageways (the way they may be driven) keep to
    /// legal legs and take no turn a slip lane replaces; some take a ramp off, some drive
    /// to where the carriageway leaves the map and go there.
    #[test]
    fn motorway_drivers_keep_to_their_carriageway() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let motorway = |leg: Leg| {
            let edge = &network.edges[leg.edge as usize];
            terrain.roads[edge.road as usize].class == crate::terrain::RoadClass::Motorway
                && edge.oneway != 0
                && !edge.single
        };
        let spots: Vec<_> = (Spawner::new(&network).spots.into_iter())
            .filter(|spot| motorway(spot.0))
            .collect();
        assert!(spots.iter().all(|spot| network.legal(spot.0)));
        let (mut ramps, mut gone, mut steps) = (0, 0, 0);
        let every = (spots.len() / 16).max(1);
        for (n, &(leg, s, _)) in spots.iter().step_by(every).enumerate() {
            let mut car =
                TrafficCar::new(world, 0, 0, leg, s, Temperament::keen(1.0), 21 + n as u64);
            let mut took_ramp = false;
            for _ in 0..60 * 60 {
                let vehicles = [car.vehicle(None)];
                drive(&mut car, 0, &vehicles, &network, &terrain, 1.0 / 60.0);
                let Some(driver) = car.driver.as_ref() else {
                    break;
                };
                steps += 1;
                let route: Vec<Leg> = driver.route.iter().copied().collect();
                assert!(route.iter().all(|&leg| network.legal(leg)), "{route:?}");
                for pair in route.windows(2) {
                    assert!(!network.dropped.contains(&(pair[0], pair[1])));
                }
                took_ramp |= slip(&network, route[0]);
            }
            ramps += usize::from(took_ramp);
            gone += usize::from(car.gone);
            assert!(!car.crashed);
        }
        println!("{ramps} drivers took a ramp, {gone} left the map, {steps} steps");
        assert!(ramps >= 1 && gone >= 1);
    }

    /// The middle of a carriageway's merge or exit lane (`Kind::Swap`) `along` its road,
    /// right of the centreline as seen driving the leg, and how open it is.
    fn swap_lane(
        (terrain, network, layouts): (&Terrain, &Network, &crate::lanes::Layouts),
        leg: Leg,
        along: f32,
    ) -> (f32, f32) {
        let r = network.edges[leg.edge as usize].road as usize;
        let layout = layouts.get(r);
        let k = (0..layout.lanes.len())
            .find(|&k| layout.lanes[k].kind == crate::lanes::Kind::Swap)
            .expect("a merge or exit lane");
        let sign = if leg.forward { 1.0 } else { -1.0 };
        let lane = layout.section(&terrain.roads[r], along).lanes[k];
        (sign * lane.middle, lane.open)
    }

    /// A driver coming along a carriageway takes the slip road off it: from the exit lane
    /// (in it where the carriageway's last leg before the ramp ends), along the ramp
    /// without stopping and on into the road it leads to.
    #[test]
    fn a_driver_takes_a_motorway_ramp() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let layouts = crate::lanes::Layouts::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
        let (off, ramp) = legs
            .filter(|&leg| network.legal(leg) && !network.edges[leg.edge as usize].single)
            .filter(|&leg| network.lane(leg).length() > 60.0)
            .find_map(|leg| {
                let road = network.edges[leg.edge as usize].road as usize;
                let class = terrain.roads[road].class;
                let ramp = network.next(leg).find(|&next| slip(&network, next))?;
                // An exit lane before it (not, say, a rest area's branch without one).
                let swap =
                    (layouts.get(road).lanes.iter()).any(|l| l.kind == crate::lanes::Kind::Swap);
                (class == crate::terrain::RoadClass::Motorway && swap).then_some((leg, ramp))
            })
            .expect("a carriageway with a ramp off it");
        let s = network.lane(off).length() - 60.0;
        let mut car = on_route(world, &[off, ramp], s, 9);
        let seen = drive_along(world, &mut car, &[], |car| {
            car.driver.as_ref().unwrap().route[0] != off
                && !slip(&network, car.driver.as_ref().unwrap().route[0])
        });
        // In the exit lane over the leg's last 20 m.
        let length = network.lane(off).length();
        let mut worst: f32 = 0.0;
        for &(leg, at, front, ..) in seen.iter().filter(|s| s.0 == off && s.1 > length - 20.0) {
            let (along, right) = across(&terrain, &network, leg, front);
            let (middle, open) = swap_lane((&terrain, &network, &layouts), leg, along);
            assert!(open > 0.9, "the exit lane is open {at:.0} m along");
            worst = worst.max((right - middle).abs());
        }
        let on_ramp: Vec<&Seen> = seen.iter().filter(|s| slip(&network, s.0)).collect();
        let slowest = on_ramp.iter().map(|s| s.3).fold(f32::INFINITY, f32::min);
        let (last, ..) = *seen.last().unwrap();
        println!(
            "at most {worst:.2} m off the exit lane's middle; {} steps on the ramp, slowest \
             {:.0} km/h, then on #{}",
            on_ramp.len(),
            slowest * 3.6,
            network.edges[last.edge as usize].road
        );
        assert!(worst < 0.5, "{worst} m off the exit lane");
        assert!(!on_ramp.is_empty() && !slip(&network, last) && last != off);
        assert!(slowest > 5.0, "slowed to {slowest} m/s on the ramp");
    }

    /// A driver coming up a slip road onto a carriageway is in the merge lane where the ramp
    /// joins and stays in it until it closes into the through lane, without slowing for
    /// the join.
    #[test]
    fn a_driver_joins_the_motorway_in_the_merge_lane() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let layouts = crate::lanes::Layouts::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
        let mut joins = 0;
        // (Slip roads, not a rest area's service road back onto the carriageway: on the
        // corridor one joins where the map has no merge lane.)
        let service = |leg: Leg| {
            let road = network.edges[leg.edge as usize].road as usize;
            let is = |r: usize| terrain.roads[r].class == crate::terrain::RoadClass::Service;
            is(road)
                || terrain.roads[road]
                    .runs_into
                    .iter()
                    .flatten()
                    .any(|&(r, _)| is(r))
        };
        for ramp in legs.filter(|&leg| network.legal(leg) && slip(&network, leg) && !service(leg)) {
            let Some(on) = network.next(ramp).find(|&next| {
                let edge = &network.edges[next.edge as usize];
                edge.oneway != 0 && !edge.single && network.has_turn_lanes(next)
            }) else {
                continue;
            };
            joins += 1;
            let s = network.lane(ramp).length() - 80.0;
            let mut car = on_route(world, &[ramp, on], s, 5);
            car.driver.as_mut().unwrap().speed = 20.0;
            // 400 m on from the ramp.
            let seen = drive_along(world, &mut car, &[], |car| car.rolled > 480.0);
            let (mut first, mut last) = (None, None);
            for &(leg, at, front, ..) in &seen {
                if slip(&network, leg) || at < 2.0 {
                    continue;
                }
                let (along, right) = across(&terrain, &network, leg, front);
                let r = network.edges[leg.edge as usize].road as usize;
                let layout = layouts.get(r);
                let swap = (layout.lanes.iter()).any(|l| l.kind == crate::lanes::Kind::Swap);
                let (middle, open) = if swap {
                    swap_lane((&terrain, &network, &layouts), leg, along)
                } else {
                    (0.0, 0.0)
                };
                if leg == on && at < 20.0 {
                    assert!(
                        open > 0.9,
                        "ramp #{}: the merge lane {open} open at {front}",
                        network.edges[ramp.edge as usize].road
                    );
                    first = Some(first.unwrap_or(0.0f32).max((right - middle).abs()));
                }
                if open < 0.02 {
                    let (middle, _) =
                        layout_lane((&terrain, &network, &layouts), leg, along, false);
                    last = Some(last.unwrap_or(0.0f32).max((right - middle).abs()));
                }
            }
            let length = network.lane(ramp).length();
            let slowest = |from: f32, to: f32| {
                (seen.iter())
                    .filter(|s| s.0 == ramp && s.1 > length - from && s.1 <= length - to)
                    .map(|s| s.3)
                    .fold(f32::INFINITY, f32::min)
            };
            let (before, joining) = (slowest(80.0, 60.0), slowest(60.0, 0.0));
            let (first, last) = (first.unwrap(), last.unwrap());
            println!(
                "ramp #{}: {first:.2} m off the merge lane's middle, then {last:.2} m off the \
                 through lane's; slowest {:.0} km/h before the join, {:.0} joining",
                network.edges[ramp.edge as usize].road,
                before * 3.6,
                joining * 3.6
            );
            assert!(first < 0.5 && last < 0.5);
            // (6.4–6.8 m/s at two ramps of the Autobahn corridor, near (11205, -9615) and
            // (8557, -5585), slowing for a bend just before the join: in the backlog; the
            // others keep over 7.)
            assert!(joining > 6.0, "slowed to {joining} m/s joining");
        }
        assert!(joins >= 2, "{joins} ramps onto a merge lane");
    }

    /// The longest leg of a motorway carriageway, the way it's driven.
    fn a_carriageway(network: &Network) -> Leg {
        let edge = (0..network.edges.len())
            .filter(|&e| network.edges[e].carriageway)
            .max_by(|&a, &b| network.edges[a].length.total_cmp(&network.edges[b].length))
            .expect("a carriageway");
        Leg {
            edge: edge as u32,
            forward: network.edges[edge].oneway > 0,
        }
    }

    /// Drivers on the motorway appear at the speed they like (`network::MOTORWAY`, the
    /// advised 130 km/h, × their share) and keep it on an open stretch.
    #[test]
    fn motorway_drivers_settle_at_their_speeds() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let leg = a_carriageway(&network);
        let tempers = [
            Temperament::keen(KEEN.0),
            Temperament::keen(1.0),
            Temperament::keen(KEEN.1),
            Temperament::aggressive(0.0, 0.0),
            Temperament::aggressive(1.0, 0.0),
        ];
        for (n, temper) in tempers.into_iter().enumerate() {
            let mut car = TrafficCar::new(world, 0, 0, leg, 50.0, temper, 3 + n as u64);
            let first = car.driver.as_ref().unwrap().speed;
            // Its speed each step, and whether no bend ahead slows it.
            let mut speeds = Vec::new();
            for _ in 0..40 * 60 {
                let vehicles = [car.vehicle(None)];
                drive(&mut car, 0, &vehicles, &network, &terrain, 1.0 / 60.0);
                let Some(driver) = car.driver.as_ref() else {
                    break;
                };
                // Not where it slows for a bend (some of the motorway's take a keen
                // driver below 140 km/h).
                let wanted = temper.speed * network::MOTORWAY;
                let path = &driver.path;
                let k = path.at.partition_point(|&a| a <= driver.along);
                let bend = (k..path.points.len())
                    .take_while(|&k| path.at[k] < driver.along + 2.0 * LOOKAHEAD)
                    .map(|k| temper.bend(path.bends[k]))
                    .fold(f32::INFINITY, f32::min);
                speeds.push((driver.speed, bend > wanted));
            }
            let wanted = temper.speed * network::MOTORWAY;
            let (low, high) = (speeds.iter())
                .skip(10 * 60)
                .filter(|s| s.1)
                .fold((f32::INFINITY, 0.0f32), |(l, h), &(v, _)| {
                    (l.min(v), h.max(v))
                });
            println!(
                "liking {:.0} km/h: appeared at {:.0}, then {:.0}-{:.0} km/h (not slowing for \
                 a bend) over {:.0} s",
                wanted * 3.6,
                first * 3.6,
                low * 3.6,
                high * 3.6,
                speeds.len() as f32 / 60.0
            );
            assert!((first - wanted).abs() < 1.0);
            assert!(speeds.len() > 20 * 60);
            // (The wildest, back up towards 175 km/h after a bend, gains slowly: its car has
            // little more to give there.)
            assert!(low > 0.92 * wanted && high < 1.03 * wanted);
        }
    }

    /// At Reckendorf the B 279's right turn at the main junction is gone (the slip lane
    /// replaces it, `network::slip_turns`), and a driver turning off there takes the slip
    /// lane into the road it leads to.
    #[test]
    fn right_turners_take_the_slip_lane_at_reckendorf() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let frame = terrain.frame.expect("Gerach has its frame");
        let (x, z) = frame.to_local(50.03331, 10.82504);
        let start = Vec2::new(x as f32, z as f32);
        let legs = || {
            (0..network.edges.len() as u32)
                .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
        };
        let lane = legs()
            .filter(|&leg| slip(&network, leg) && network.legal(leg))
            .find(|&leg| network.lane(leg).points[0].distance(start) < 15.0)
            .expect("Reckendorf's slip lane");
        let before = legs()
            .filter(|&leg| network.legal(leg) && !slip(&network, leg))
            .filter(|&leg| network.lane(leg).length() > 60.0)
            .find(|&leg| network.next(leg).any(|next| next == lane))
            .expect("the B 279 into the slip lane");
        // The main junction's right turn from the B 279 is dropped.
        let dropped = (network.dropped.iter())
            .filter(|(into, _)| network.lane(*into).points.last().unwrap().distance(start) < 100.0)
            .count();
        assert!(dropped >= 1);
        let s = network.lane(before).length() - 60.0;
        let mut car = on_route(world, &[before, lane], s, 13);
        let seen = drive_along(world, &mut car, &[], |car| {
            let leg = car.driver.as_ref().unwrap().route[0];
            leg != before && !slip(&network, leg)
        });
        let on_lane = seen.iter().filter(|s| s.0 == lane).count();
        let (last, ..) = *seen.last().unwrap();
        println!("{on_lane} steps on the slip lane, {dropped} turns dropped near it");
        assert!(on_lane > 30 && last != before && !slip(&network, last));
    }

    /// A driver reaching the end of a one-way road with nothing legal on (the motorway's
    /// carriageway leaving the map) goes there: not turned round, not crashed.
    #[test]
    fn a_driver_at_a_one_way_dead_end_goes() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let end = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
            .find(|&leg| {
                network.legal(leg)
                    && network.next(leg).next().is_none()
                    && network.turn_back(leg).is_none()
            })
            .expect("a one-way dead end");
        let length = network.lane(end).length();
        let mut car = on_route(world, &[end], (length - 200.0).max(0.0), 17);
        let seen = drive_along(world, &mut car, &[], |_| false);
        let &(leg, s, ..) = seen.last().unwrap();
        println!("went {:.1} m before the end", length - s);
        assert!(car.gone && !car.crashed && car.driver.is_none());
        assert_eq!(leg, end);
        assert!(network.lane(end).length() - s < 2.0);
    }

    /// A car standing in the turn lane holds up only the drivers turning there: one going
    /// straight on drives past it, one turning left stops behind it (moving over where
    /// the turn lane opens, it follows the car in it), neither touches it.
    #[test]
    fn a_car_waiting_to_turn_holds_up_only_the_turners() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let [before, pocket, left, straight] = a_pocket(&network);
        let s = network.lane(before).length() - 70.0;
        // The one waiting: stopped 25 m before the junction, in the turn lane.
        let mut waiting = on_route(world, &[before, pocket, left], s, 5);
        let length = network.lane_in(pocket, LaneChoice::Left).length();
        drive_along(world, &mut waiting, &[], |car| {
            let driver = car.driver.as_ref().unwrap();
            driver.route[0] == pocket && driver.start + driver.along > length - 25.0
        });
        crash(&mut waiting);
        waiting.body.velocity = Vec3::ZERO;
        waiting.body.angular_velocity = Vec3::ZERO;

        let mut through = on_route(world, &[before, pocket, straight], s, 3);
        let seen = drive_along(world, &mut through, &[&waiting], |car| {
            car.driver.as_ref().unwrap().route[0] == straight
        });
        let slowest = (seen.iter())
            .filter(|s| s.0 == pocket)
            .map(|s| s.3)
            .fold(f32::INFINITY, f32::min);
        assert_eq!(seen.last().unwrap().0, straight, "got through");
        assert!(
            slowest > 5.0,
            "slowed to {slowest} m/s beside the waiting car"
        );

        let mut turner = on_route(world, &[before, pocket, left], s, 7);
        let seen = drive_along(world, &mut turner, &[&waiting], |car| {
            car.driver.as_ref().unwrap().speed < STANDING
        });
        let &(leg, _, front, speed, _) = seen.last().unwrap();
        let gap = front.distance(waiting.body.position.xz());
        println!(
            "through slowest {:.0} km/h; the turner stopped {gap:.1} m from the waiting car's middle",
            slowest * 3.6
        );
        assert!(speed < STANDING && leg == pocket, "stopped in the pocket");
        assert!(gap < 12.0, "behind the waiting car: {gap} m");
    }

    std::thread_local! {
        /// The server's clock as `step_all` keeps it, for the traffic lights: from 0 in each
        /// test (each runs on a thread of its own), on by each step.
        static CLOCK: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    }

    /// Steps `cars` (and players' `visitors`) as `step` does: who goes into narrow parts
    /// and (with `give`) at junctions (the lights by `CLOCK`), then each driver or wreck;
    /// cars that touch crash. How many crashed in the step.
    fn step_all(
        (network, terrain): (&Network, &Terrain),
        cars: &mut [TrafficCar],
        visitors: &[Visitor],
        give: bool,
        dt: f32,
    ) -> usize {
        // (Those gone, as `step` despawns them, far away.)
        let vehicles: Vec<Vehicle> = (cars.iter())
            .map(|car| {
                let mut vehicle = car.vehicle(None);
                if car.gone {
                    vehicle.at = Vec2::splat(1e9);
                }
                vehicle
            })
            .chain(visitors.iter().map(|v| Vehicle::of(&v.body, &v.hull, None)))
            .collect();
        let at: Vec<(Vec2, Realm)> = (visitors.iter())
            .map(|v| (v.body.position.xz(), Realm::NORMAL))
            .collect();
        let mut refs: Vec<(&mut TrafficCar, Realm)> =
            cars.iter_mut().map(|car| (car, Realm::NORMAL)).collect();
        admit(network, &mut refs, &at, dt);
        let clock = CLOCK.get();
        CLOCK.set(clock + f64::from(dt));
        if give {
            give_way(network, &mut refs, &vehicles, clock, dt);
        }
        let mut contacts = Vec::new();
        for (i, car) in cars.iter_mut().enumerate() {
            if car.driver.is_some() {
                drive(car, i, &vehicles, network, terrain, dt);
            } else if !car.gone {
                tumble(car, terrain, &mut contacts, dt);
            }
        }
        let mut crashed = 0;
        for i in 0..cars.len() {
            for j in i + 1..cars.len() {
                let (a, b) = cars.split_at_mut(j);
                let (a, b) = (&mut a[i], &mut b[0]);
                if a.gone || b.gone {
                    continue;
                }
                if let Some(contact) = a.placed_hull().contact(&b.placed_hull()) {
                    crashed += usize::from(a.driver.is_some()) + usize::from(b.driver.is_some());
                    crash(a);
                    crash(b);
                    collision::resolve(&mut a.body, Some(&mut b.body), &[contact], OBSTACLE, dt);
                }
            }
            for v in visitors {
                let hull = v.hull.placed(v.body.position, v.body.rotation);
                if cars[i].driver.is_some() && cars[i].placed_hull().contact(&hull).is_some() {
                    crashed += 1;
                    crash(&mut cars[i]);
                }
            }
        }
        crashed
    }

    /// A route through a junction's turn: legs back from its leg in for at least `before`
    /// (the same road where it goes on), the turn's legs, and where on the first leg's lane
    /// to start so that its leg in's lane ends `before` ahead.
    fn through(network: &Network, junction: u32, turn: usize, before: f32) -> (Vec<Leg>, f32) {
        let junction = &network.junctions.list[junction as usize];
        let turn = &junction.turns[turn];
        let back = |leg: Leg| Leg {
            edge: leg.edge,
            forward: !leg.forward,
        };
        let mut route = vec![junction.entrances[turn.entrance].leg];
        let mut length = network.lane(route[0]).length();
        while length < before + 1.0 {
            let first = route[0];
            let road = network.edges[first.edge as usize].road;
            let mut ways: Vec<Leg> = (network.next(back(first)))
                .map(back)
                .filter(|&l| network.legal(l) && !route.iter().any(|r| r.edge == l.edge))
                .collect();
            // Onto a one-way road (a roundabout's ring): the legs into its start.
            if ways.is_empty() {
                let node = network.start(first);
                ways = (network.nodes[node as usize].edges.iter())
                    .map(|&edge| Leg {
                        edge,
                        forward: network.edges[edge as usize].ends[1] == node,
                    })
                    .filter(|&l| network.legal(l) && !route.iter().any(|r| r.edge == l.edge))
                    .collect();
            }
            let Some(&way) = (ways.iter())
                .find(|l| network.edges[l.edge as usize].road == road)
                .or(ways.first())
            else {
                break;
            };
            length += network.lane(way).length();
            route.insert(0, way);
        }
        route.extend(&turn.legs);
        (route, (length - before).max(0.0))
    }

    /// The give-way junction in Gerach (`junctions.rs`' tests): its index, its side road's
    /// entrance (giving way) and the two with priority.
    fn the_give_way_junction(terrain: &Terrain, network: &Network) -> (u32, usize, [usize; 2]) {
        use junctions::Rule;
        let frame = terrain.frame.expect("Gerach has its frame");
        let (x, z) = frame.to_local(49.98886, 10.84716);
        let p = Vec2::new(x as f32, z as f32);
        let j = (network.junctions.list.iter())
            .position(|j| {
                (j.entrances.iter())
                    .any(|e| network.lane(e.leg).points.last().unwrap().distance(p) < 15.0)
            })
            .expect("the junction");
        let junction = &network.junctions.list[j];
        let rule = |r: Rule| {
            (0..junction.entrances.len()).filter(move |&k| junction.entrances[k].rule == r)
        };
        let side = rule(Rule::GiveWay).next().unwrap();
        let first: Vec<usize> = rule(Rule::Priority).collect();
        (j as u32, side, [first[0], first[1]])
    }

    /// What became of a driver in a junction test: when it came, the longest it was held
    /// giving way (s), and when it was through the junction (s).
    #[derive(Debug, Default, Clone, Copy)]
    struct Passage {
        came: f32,
        held: f32,
        entered: bool,
        through: Option<f32>,
        crashed: bool,
    }

    /// Drivers along `arrivals` (when each comes, its route and where on it it starts;
    /// each starts once no car is within 20 m of its start) stepped with `step_all` until
    /// each is through `junction` and 30 m on (or crashed), or `until` (s): what became of
    /// each.
    fn at_junction(
        world: (&Shared, &Network, &Terrain),
        junction: u32,
        arrivals: &[(f32, Vec<Leg>, f32)],
        until: f32,
    ) -> Vec<Passage> {
        at_junction_watched(world, junction, arrivals, until, |_, _| {})
    }

    /// `at_junction`, with `watch` shown the cars after each step and the clock their
    /// lights went by.
    fn at_junction_watched(
        world: (&Shared, &Network, &Terrain),
        junction: u32,
        arrivals: &[(f32, Vec<Leg>, f32)],
        until: f32,
        mut watch: impl FnMut(&[TrafficCar], f64),
    ) -> Vec<Passage> {
        let (_, network, terrain) = world;
        let dt = 1.0 / 30.0;
        let (mut cars, mut who): (Vec<TrafficCar>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut seen = vec![Passage::default(); arrivals.len()];
        let mut waiting: Vec<usize> = (0..arrivals.len()).collect();
        let mut time = 0.0;
        while time < until && !(waiting.is_empty() && cars.is_empty()) {
            waiting.retain(|&k| {
                let (when, route, s) = &arrivals[k];
                let start = network.lane(route[0]).point(*s);
                let near = |c: &TrafficCar| c.body.position.xz().distance(start) < 20.0;
                if *when > time || cars.iter().any(near) {
                    return true;
                }
                let mut car = on_route(world, route, *s, 31 + k as u64);
                car.id = k as u32 + 1;
                cars.push(car);
                who.push(k);
                seen[k].came = time;
                false
            });
            let clock = CLOCK.get();
            step_all((network, terrain), &mut cars, &[], true, dt);
            watch(&cars, clock);
            time += dt;
            let mut done = Vec::new();
            for (i, car) in cars.iter().enumerate() {
                let passage = &mut seen[who[i]];
                let Some(driver) = &car.driver else {
                    passage.crashed = true;
                    done.push(i);
                    continue;
                };
                if let Some(give) = driver.give.filter(|g| g.junction == junction) {
                    passage.held = passage.held.max(give.waited);
                }
                // In it, then out of it (some way on; not coming to it again).
                let inside = (driver.crossings.iter())
                    .find(|c| c.junction == junction && c.entry < driver.along);
                passage.entered |= inside.is_some();
                if passage.entered && inside.is_none() {
                    passage.through = Some(time);
                    done.push(i);
                } else if car.gone {
                    done.push(i);
                }
            }
            for &i in done.iter().rev() {
                cars.remove(i);
                who.remove(i);
            }
        }
        for (k, passage) in seen.iter().enumerate() {
            println!("{k}: {passage:?}");
        }
        seen
    }

    /// A side road with a give-way line: a driver coming out of it waits while a stream of
    /// drivers passes on the road with priority, then goes; nobody touches anyone.
    #[test]
    fn a_side_road_waits_for_a_passing_stream() {
        const STREAM: usize = 5;
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (j, side, first) = the_give_way_junction(&terrain, &network);
        let junction = &network.junctions.list[j as usize];
        // A way out of the side road, and one on the road with priority it gives way to.
        let (out, past) = (junction.conflicts.iter())
            .filter_map(|c| {
                let y = c.yields?;
                let (a, b) = (c.turns[y], c.turns[1 - y]);
                (junction.turns[a].entrance == side && first.contains(&junction.turns[b].entrance))
                    .then_some((a, b))
            })
            .next()
            .expect("the side road gives way");
        let (side_route, s) = through(&network, j, out, 40.0);
        let (stream_route, t) = through(&network, j, past, 80.0);
        let mut arrivals: Vec<(f32, Vec<Leg>, f32)> = (0..STREAM)
            .map(|k| (2.5 * k as f32, stream_route.clone(), t))
            .collect();
        arrivals.push((5.0, side_route, s));
        let seen = at_junction(world, j, &arrivals, 90.0);
        let side_car = seen.last().unwrap();
        let before = (seen[..STREAM].iter())
            .filter(|p| p.through.unwrap() < side_car.through.unwrap())
            .count();
        println!("{before} of the stream went before the side road's driver");
        assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
        assert!(side_car.held > 3.0, "waited: {side_car:?}");
        assert!(before >= 3, "waited while the stream passed");
    }

    /// A driver turning left on the road with priority waits for one coming the other way
    /// going straight on, then turns.
    #[test]
    fn a_left_turner_waits_for_oncoming_traffic() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (j, _, first) = the_give_way_junction(&terrain, &network);
        let junction = &network.junctions.list[j as usize];
        let (left, straight) = (junction.conflicts.iter())
            .filter_map(|c| {
                let y = c.yields?;
                let (a, b) = (&junction.turns[c.turns[y]], &junction.turns[c.turns[1 - y]]);
                (first.contains(&a.entrance)
                    && first.contains(&b.entrance)
                    && a.side == -1
                    && b.side == 0)
                    .then_some((c.turns[y], c.turns[1 - y]))
            })
            .next()
            .expect("a left turn across oncoming traffic");
        let (turning, s) = through(&network, j, left, 35.0);
        let (coming, t) = through(&network, j, straight, 50.0);
        let seen = at_junction(world, j, &[(0.0, turning, s), (0.0, coming, t)], 60.0);
        assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
        assert!(seen[0].held > 0.5, "waited: {:?}", seen[0]);
        assert!(seen[0].through.unwrap() > seen[1].through.unwrap());
    }

    /// Drivers coming from all four sides of a right-before-left crossing in a village for
    /// three minutes, each side one every 4–12 s, turning any way: every one gets through,
    /// none waits for good.
    #[test]
    fn nobody_waits_for_good_at_a_busy_junction() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let frame = terrain.frame.expect("Gerach has its frame");
        let (x, z) = frame.to_local(49.98381, 10.85183);
        let p = Vec2::new(x as f32, z as f32);
        let j = (network.junctions.list.iter())
            .position(|j| {
                (j.entrances.iter())
                    .any(|e| network.lane(e.leg).points.last().unwrap().distance(p) < 15.0)
            })
            .expect("the crossing") as u32;
        let junction = &network.junctions.list[j as usize];
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        let mut arrivals = Vec::new();
        for entrance in 0..junction.entrances.len() {
            let turns: Vec<usize> = (0..junction.turns.len())
                .filter(|&t| junction.turns[t].entrance == entrance)
                .collect();
            let mut time = rng.range((0.0, 4.0));
            while time < 180.0 {
                let turn = turns[(rng.next() * turns.len() as f32) as usize % turns.len()];
                let (route, s) = through(&network, j, turn, 50.0);
                arrivals.push((time, route, s));
                time += rng.range((8.0, 20.0));
            }
        }
        arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let seen = at_junction(world, j, &arrivals, 400.0);
        let longest = seen.iter().map(|p| p.held).fold(0.0, f32::max);
        let crashed = seen.iter().filter(|p| p.crashed).count();
        let waited = seen.iter().filter(|p| p.held > 0.0).count();
        println!(
            "{} drivers, {waited} waited, the longest {longest:.1} s, {crashed} crashed",
            seen.len()
        );
        assert!(
            seen.iter().all(|p| p.crashed || p.through.is_some()),
            "all got through"
        );
        assert!(waited > 5, "they met");
        assert!(longest < 40.0, "{longest} s");
        assert!(crashed <= 2, "{crashed} crashed");
    }

    /// Forty drivers on the map's roads for three minutes, giving way at junctions and
    /// not: fewer crash giving way.
    #[test]
    fn giving_way_makes_fewer_junction_crashes() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
        let spots: Vec<_> = (Spawner::new(&network).spots.into_iter())
            .filter(|spot| spot.2.distance(center) < 500.0)
            .collect();
        let run = |give: bool| {
            let mut rng = Rng(777);
            let mut cars: Vec<TrafficCar> = Vec::new();
            let mut tries = 0;
            while cars.len() < 40 && tries < 10_000 {
                tries += 1;
                let (leg, s, p) = spots[(rng.next() * spots.len() as f32) as usize % spots.len()];
                if cars
                    .iter()
                    .all(|car| car.body.position.xz().distance(p) > SPAWN_GAP)
                {
                    let temper = Temperament::roll(&mut rng);
                    let world = (&catalogue, &network, &terrain);
                    let mut car = TrafficCar::new(world, 0, 0, leg, s, temper, rng.0);
                    car.id = cars.len() as u32 + 1;
                    cars.push(car);
                }
            }
            let (mut crashed, mut travelled) = (0, 0.0);
            let dt = 1.0 / 60.0;
            let start = std::time::Instant::now();
            for _ in 0..180 * 60 {
                crashed += step_all((&network, &terrain), &mut cars, &[], give, dt);
                travelled += (cars.iter().filter_map(|c| c.driver.as_ref()))
                    .map(|d| d.speed * dt)
                    .sum::<f32>();
            }
            (crashed, travelled / 1000.0, start.elapsed() / (180 * 60))
        };
        let (with, km, step) = run(true);
        let (without, km_without, step_without) = run(false);
        println!(
            "giving way: {with} crashed ({km:.0} km driven, {step:?} a step); not: {without} \
             ({km_without:.0} km, {step_without:?})"
        );
        assert!(with < without);
        assert!(km > 0.8 * km_without, "kept moving");
    }

    /// A straight stretch of a two-way road with a lane each way, `length` long within one
    /// edge (no junction on it), its limit no more than `top` (m/s): its leg, where it
    /// starts along its lane, and which way it goes.
    fn a_straight(network: &Network, length: f32, top: f32) -> (Leg, f32, Vec2) {
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
        for leg in legs {
            let edge = &network.edges[leg.edge as usize];
            let lane = network.lane(leg);
            if edge.oneway != 0 || edge.single || lane.length() < length + 60.0 {
                continue;
            }
            let mut s = 30.0;
            while s + length < lane.length() - 30.0 {
                let (a, b) = (lane.point(s), lane.point(s + length));
                let direction = (b - a).normalize();
                let straight = (lane.points.iter().zip(&lane.at))
                    .filter(|(_, at)| (s..s + length).contains(*at))
                    .all(|(p, _)| direction.perp_dot(*p - a).abs() < 2.0);
                let slow = (0..=(length / 20.0) as usize)
                    .all(|k| network.limit(leg, s + 20.0 * k as f32) <= top);
                if straight && slow {
                    return (leg, s, direction);
                }
                s += 50.0;
            }
        }
        panic!("no straight {length} m long");
    }

    /// A driver set off `s` along `leg`'s lane with `temper`, going `speed`.
    fn set_off(
        world: (&Shared, &Network, &Terrain),
        leg: Leg,
        s: f32,
        temper: Temperament,
        speed: f32,
        seed: u64,
    ) -> TrafficCar {
        let mut car = on_route(world, &[leg], s, seed);
        let driver = car.driver.as_mut().unwrap();
        driver.temper = temper;
        driver.speed = speed;
        driver.shifter.cruise(speed);
        car
    }

    /// The other way along a leg.
    fn reverse(leg: Leg) -> Leg {
        Leg {
            edge: leg.edge,
            forward: !leg.forward,
        }
    }

    /// A slow driver (going under half the limit) on a straight, a keen one behind it: it
    /// pulls out signalling left, passes, pulls back in signalling right, and is ahead of
    /// it; nobody touches anyone.
    #[test]
    fn a_driver_passes_a_slow_driver_on_a_straight() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
        let limit = network.limit(leg, s);
        let slow = Temperament::keen(0.45);
        let mut cars = vec![
            set_off(world, leg, s + 25.0, slow, 0.45 * limit, 3),
            set_off(world, leg, s, Temperament::keen(KEEN.1), 0.45 * limit, 5),
        ];
        let looks = FactoryLooks::default().get(&catalogue, 0, 0);
        let (mut left, mut right, mut passed_at) = (false, false, None);
        let dt = 1.0 / 60.0;
        for step in 0..40 * 60 {
            assert_eq!(step_all((&network, &terrain), &mut cars, &[], true, dt), 0);
            let shown = cars[1].motion(&looks).lamps.indicators;
            left |= shown == [true, false];
            right |= shown == [false, true];
            let ahead = (cars[1].body.position - cars[0].body.position)
                .xz()
                .dot(direction);
            if ahead > 10.0 && passed_at.is_none() {
                passed_at = Some(step as f32 * dt);
            }
            if passed_at.is_some() && cars[1].driver.as_ref().unwrap().overtake.is_none() {
                break;
            }
        }
        println!(
            "{:.0} km/h limit: passed after {passed_at:?} s",
            limit * 3.6
        );
        assert!(passed_at.is_some(), "got past");
        assert!(left && right, "signalled out and back in");
        assert!(
            cars[1].driver.as_ref().unwrap().overtake.is_none(),
            "back in its lane"
        );
    }

    /// How a driver of `temper` behind a slow one on a straight did with another coming
    /// the other way from `coming` m ahead: whether it pulled out while that one was still
    /// ahead of it, and whether it got past the slow one; and whether anyone crashed.
    fn with_one_coming(temper: Temperament, coming: f32) -> (bool, bool, bool) {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
        let limit = network.limit(leg, s);
        let back = network.lane(reverse(leg)).length() - s - coming;
        let mut cars = vec![
            set_off(
                world,
                leg,
                s + 20.0,
                Temperament::keen(0.45),
                0.45 * limit,
                3,
            ),
            set_off(world, leg, s, temper, 0.45 * limit, 5),
            set_off(world, reverse(leg), back, Temperament::keen(1.0), limit, 7),
        ];
        let (mut early, mut crashed) = (false, false);
        let dt = 1.0 / 60.0;
        for _ in 0..40 * 60 {
            crashed |= step_all((&network, &terrain), &mut cars, &[], true, dt) > 0;
            if crashed {
                break;
            }
            let ahead = |a: &TrafficCar, b: &TrafficCar| {
                (a.body.position - b.body.position).xz().dot(direction)
            };
            let out = cars[1]
                .driver
                .as_ref()
                .is_some_and(|d| d.overtake.is_some());
            early |= out && ahead(&cars[2], &cars[1]) > 0.0;
        }
        let past = (cars[1].body.position - cars[0].body.position)
            .xz()
            .dot(direction)
            > 0.0;
        (early, past, crashed)
    }

    /// Behind a slow driver with one coming the other way, a calm driver doesn't pull out
    /// before it's gone by; an aggressive one pulls out at once and gets past.
    #[test]
    fn aggressive_drivers_pass_where_calm_ones_dont() {
        let calm = with_one_coming(Temperament::keen(0.92), 400.0);
        let wild = with_one_coming(Temperament::aggressive(0.5, -1.0), 400.0);
        println!("calm (out early, past, crashed): {calm:?}; aggressive: {wild:?}");
        assert!(!calm.0 && !calm.2, "calm: {calm:?}");
        assert!(wild.0 && wild.1, "aggressive: {wild:?}");
    }

    /// Drivers behind slow ones along a long winding road: whenever one pulls out, the
    /// lane ahead runs straight (within 6 m of straight ahead) for 150 m.
    #[test]
    fn nobody_passes_into_a_bend() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        // The longest straight on a lane: the farthest it stays within 2 m of where it
        // heads, from anywhere on it.
        let straight = |leg: Leg| {
            let lane = network.lane(leg);
            let mut best = 0.0f32;
            let mut s = 0.0;
            while s < lane.length() {
                let (a, d) = (lane.point(s), lane.direction(s));
                let far = (lane.points.iter().zip(&lane.at))
                    .find(|(p, at)| **at > s && d.perp_dot(**p - a).abs() > 2.0)
                    .map_or(lane.length() - s, |(_, at)| at - s);
                best = best.max(far);
                s += 20.0;
            }
            best
        };
        // Two-way legs over 1 km long without a straight of 200 m.
        let legs: Vec<Leg> = (0..network.edges.len() as u32)
            .map(|edge| Leg {
                edge,
                forward: true,
            })
            .filter(|&leg| {
                let edge = &network.edges[leg.edge as usize];
                edge.oneway == 0
                    && !edge.single
                    && network.lane(leg).length() > 1000.0
                    && straight(leg) < 200.0
            })
            .collect();
        assert!(!legs.is_empty(), "a long winding road");
        let (mut starts, mut steps) = (0, 0);
        for (n, &leg) in legs.iter().enumerate() {
            let lane = network.lane(leg);
            let limit = network.limit(leg, 30.0);
            let mut cars = vec![
                set_off(
                    world,
                    leg,
                    50.0,
                    Temperament::keen(0.45),
                    0.45 * limit,
                    3 + n as u64,
                ),
                set_off(
                    world,
                    leg,
                    20.0,
                    Temperament::keen(1.0),
                    0.45 * limit,
                    5 + n as u64,
                ),
            ];
            let dt = 1.0 / 60.0;
            while cars
                .iter()
                .all(|c| c.driver.as_ref().is_some_and(|d| d.route[0] == leg))
            {
                let was = cars[1].driver.as_ref().unwrap().overtake.is_some();
                step_all((&network, &terrain), &mut cars, &[], true, dt);
                steps += 1;
                let driver = cars[1].driver.as_ref().unwrap();
                if driver.overtake.is_some() && !was {
                    starts += 1;
                    let s = driver.start + driver.along;
                    let (a, d) = (lane.point(s), lane.direction(s));
                    for k in 0..15 {
                        let p = lane.point(s + 10.0 * k as f32);
                        assert!(d.perp_dot(p - a).abs() < 6.0, "pulled out into a bend");
                    }
                }
            }
        }
        println!(
            "{} winding legs, {steps} steps behind slow ones, {starts} pulled out",
            legs.len()
        );
        assert!(steps > 60 * 60);
    }

    /// A player's car standing in the lane on a straight: the queue of drivers coming up
    /// behind it gets past it, one after another, at a walk; nobody touches anyone.
    #[test]
    fn a_queue_gets_past_a_players_car_standing_in_the_lane() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
        let lane = network.lane(leg);
        let visitor = {
            let at = s + 150.0;
            let (p, d) = (lane.point(at), lane.direction(at));
            let mut car = TrafficCar::parked(&catalogue, 0, 0);
            let half = car.wheels.wheelbase / 2.0;
            car.body.position.y = f32::NEG_INFINITY;
            car.place(&terrain, p + d * half, p - d * half, 0.0, 0.0);
            Visitor {
                body: car.body.clone(),
                hull: car.hull,
                horn: false,
            }
        };
        let limit = network.limit(leg, s);
        let mut cars: Vec<TrafficCar> = (0..3)
            .map(|k| {
                let temper = Temperament::keen(0.9 + 0.1 * k as f32);
                set_off(
                    world,
                    leg,
                    s + 40.0 - 30.0 * k as f32,
                    temper,
                    0.5 * limit,
                    3 + k,
                )
            })
            .collect();
        let at = visitor.body.position.xz();
        let dt = 1.0 / 60.0;
        let mut time = 0.0;
        while time < 90.0 {
            let crashed = step_all(
                (&network, &terrain),
                &mut cars,
                std::slice::from_ref(&visitor),
                true,
                dt,
            );
            assert_eq!(crashed, 0, "touched at {time:.1} s");
            time += dt;
            if cars
                .iter()
                .all(|c| (c.body.position.xz() - at).dot(direction) > 20.0)
            {
                break;
            }
        }
        println!("all three past the player's car after {time:.1} s");
        assert!(time < 90.0, "all got past");
    }

    /// A driver on the carriageway `leg`, `s` along it in lane `lane` (`motorway::Lanes`)
    /// with `temper`, going `speed`.
    fn in_lane(
        world: (&Shared, &Network, &Terrain),
        (leg, s, lane): (Leg, f32, i8),
        temper: Temperament,
        speed: f32,
        seed: u64,
    ) -> TrafficCar {
        let (_, network, terrain) = world;
        let mut car = set_off(world, leg, s, temper, speed, seed);
        assert!(network.edges[leg.edge as usize].carriageway);
        let wheelbase = car.wheels.wheelbase;
        let driver = car.driver.as_mut().unwrap();
        driver.lanes = Some(motorway::Lanes::new(lane));
        let (front, direction) = driver.front(&driver.path);
        driver.rear = front - direction * wheelbase;
        let rear = driver.rear;
        car.place(terrain, front, rear, speed, 0.0);
        car
    }

    /// Where a car is along `leg`'s lane (its middle, m).
    fn along_lane(network: &Network, leg: Leg, car: &TrafficCar) -> f32 {
        let lane = network.lane(leg);
        let p = car.body.position.xz();
        let mut best = (f32::INFINITY, 0.0);
        for k in 0..lane.points.len() - 1 {
            let d = lane.points[k + 1] - lane.points[k];
            let t = ((p - lane.points[k]).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let q = lane.points[k] + d * t;
            if q.distance(p) < best.0 {
                best = (q.distance(p), lane.at[k] + t * d.length());
            }
        }
        best.1
    }

    /// A keen driver coming up behind a slow one in the right lane of the motorway passes
    /// it in the left lane and goes back right; the slow one keeps right.
    #[test]
    fn a_fast_driver_passes_a_slow_one_on_the_left() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let leg = a_carriageway(&network);
        let slow = Temperament::keen(0.7);
        let fast = Temperament::keen(KEEN.1);
        let mut cars = vec![
            in_lane(
                world,
                (leg, 400.0, 0),
                slow,
                slow.speed * network::MOTORWAY,
                1,
            ),
            in_lane(
                world,
                (leg, 250.0, 0),
                fast,
                fast.speed * network::MOTORWAY,
                2,
            ),
        ];
        let (mut lanes, mut time, mut out) = (vec![0i8], 0.0, None);
        let mut slowest: f32 = f32::INFINITY;
        while time < 60.0 {
            let crashed = step_all((&network, &terrain), &mut cars, &[], false, 1.0 / 60.0);
            assert_eq!(crashed, 0);
            time += 1.0 / 60.0;
            let (Some(a), Some(b)) = (cars[0].driver.as_ref(), cars[1].driver.as_ref()) else {
                break;
            };
            assert_eq!(a.lanes.unwrap().lane, 0, "the slow one keeps right");
            let lane = b.lanes.unwrap().lane;
            if *lanes.last().unwrap() != lane {
                lanes.push(lane);
                out.get_or_insert(time);
            }
            slowest = slowest.min(b.speed);
            let ahead = along_lane(&network, leg, &cars[1]) - along_lane(&network, leg, &cars[0]);
            if lanes.len() >= 3 && ahead > 50.0 {
                break;
            }
        }
        let ahead = along_lane(&network, leg, &cars[1]) - along_lane(&network, leg, &cars[0]);
        println!(
            "lanes {lanes:?}, out after {:.1} s, slowest {:.0} km/h, {ahead:.0} m ahead after \
             {time:.1} s",
            out.unwrap_or(f32::NAN),
            slowest * 3.6
        );
        assert_eq!(lanes, [0, 1, 0], "out to the left and back");
        assert!(ahead > 50.0);
        assert!(
            slowest > slow.speed * network::MOTORWAY + 2.0,
            "it didn't wait behind"
        );
    }

    /// A keen driver in the right lane coming up to a player's car going slower in the
    /// left lane doesn't pass it on the right: it keeps behind it.
    #[test]
    fn nobody_passes_on_the_right() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let leg = a_carriageway(&network);
        let fast = Temperament::keen(KEEN.1);
        let mut cars = vec![in_lane(world, (leg, 200.0, 0), fast, 36.0, 3)];
        // The player's car: 100 km/h in the left lane, from 120 m ahead.
        let (mut at, speed) = (320.0, 100.0 / 3.6);
        let mut player = TrafficCar::parked(&catalogue, 0, 0);
        player.body.position.y = f32::NEG_INFINITY;
        let half = player.wheels.wheelbase / 2.0;
        let lane = network.lane(leg);
        let mut behind = f32::INFINITY;
        for _ in 0..40 * 60 {
            let middle = lane.point(at)
                + overtaking::left(lane.direction(at)) * {
                    motorway::middle(&network.across(leg, at), 1)
                };
            let d = lane.direction(at);
            player.place(&terrain, middle + d * half, middle - d * half, speed, 0.0);
            let visitor = Visitor {
                body: player.body.clone(),
                hull: player.hull,
                horn: false,
            };
            let crashed = step_all(
                (&network, &terrain),
                &mut cars,
                &[visitor],
                false,
                1.0 / 60.0,
            );
            assert_eq!(crashed, 0);
            at += speed / 60.0;
            behind = behind.min(at - along_lane(&network, leg, &cars[0]));
        }
        let driver = cars[0].driver.as_ref().unwrap();
        println!(
            "at least {behind:.0} m behind the player's car, going {:.0} km/h in lane {}",
            driver.speed * 3.6,
            driver.lanes.unwrap().lane
        );
        assert!(behind > 5.0, "passed on the right");
        assert!(driver.speed < speed + 1.0);
    }

    /// Drivers coming up to a player's car standing in the right lane of the motorway go
    /// round it in the left lane (nothing holds the carriageway for good).
    #[test]
    fn drivers_go_round_a_car_standing_on_the_motorway() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let leg = a_carriageway(&network);
        let lane = network.lane(leg);
        let at = 600.0;
        let mut player = TrafficCar::parked(&catalogue, 0, 0);
        player.body.position.y = f32::NEG_INFINITY;
        let half = player.wheels.wheelbase / 2.0;
        let (p, d) = (lane.point(at), lane.direction(at));
        player.place(&terrain, p + d * half, p - d * half, 0.0, 0.0);
        let visitor = Visitor {
            body: player.body.clone(),
            hull: player.hull,
            horn: false,
        };
        let mut cars: Vec<TrafficCar> = (0..3)
            .map(|k| {
                let temper = Temperament::keen(0.9 + 0.1 * k as f32);
                let speed = temper.speed * network::MOTORWAY;
                in_lane(
                    world,
                    (leg, 300.0 - 60.0 * k as f32, 0),
                    temper,
                    speed,
                    5 + k as u64,
                )
            })
            .collect();
        let mut time = 0.0;
        while time < 60.0 {
            let crashed = step_all(
                (&network, &terrain),
                &mut cars,
                std::slice::from_ref(&visitor),
                false,
                1.0 / 60.0,
            );
            assert_eq!(crashed, 0);
            time += 1.0 / 60.0;
            if cars
                .iter()
                .all(|car| along_lane(&network, leg, car) > at + 20.0)
            {
                break;
            }
        }
        let slowest = (cars.iter())
            .map(|car| car.driver.as_ref().unwrap().speed)
            .fold(f32::INFINITY, f32::min);
        println!(
            "all three past the standing car after {time:.1} s, the slowest going {:.0} km/h by then",
            slowest * 3.6
        );
        assert!(time < 60.0, "all got past");
    }

    /// A calm driver behind a slow one doesn't pull out in front of an aggressive one
    /// coming fast in the left lane: it waits until that one has gone by, then passes.
    #[test]
    fn a_calm_driver_doesnt_cut_in_front_of_a_faster_one() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let leg = a_carriageway(&network);
        let slow = Temperament::keen(0.7);
        let calm = Temperament::keen(KEEN.0);
        let wild = Temperament::aggressive(1.0, 0.0);
        let mut cars = vec![
            in_lane(
                world,
                (leg, 330.0, 0),
                slow,
                slow.speed * network::MOTORWAY,
                1,
            ),
            in_lane(
                world,
                (leg, 290.0, 0),
                calm,
                slow.speed * network::MOTORWAY,
                2,
            ),
            in_lane(
                world,
                (leg, 200.0, 1),
                wild,
                wild.speed * network::MOTORWAY,
                3,
            ),
        ];
        let (mut time, mut out, mut hardest) = (0.0, None, 0.0f32);
        let mut speed = cars[2].driver.as_ref().unwrap().speed;
        while time < 40.0 && out.is_none() {
            let crashed = step_all((&network, &terrain), &mut cars, &[], false, 1.0 / 60.0);
            assert_eq!(crashed, 0);
            time += 1.0 / 60.0;
            let wild = cars[2].driver.as_ref().unwrap();
            hardest = hardest.max((speed - wild.speed) * 60.0);
            speed = wild.speed;
            if cars[1].driver.as_ref().unwrap().lanes.unwrap().lane == 1 {
                let gap = along_lane(&network, leg, &cars[2]) - along_lane(&network, leg, &cars[1]);
                out = Some((time, gap));
            }
        }
        let (time, gap) = out.expect("the calm one passed");
        println!(
            "the calm one pulled out after {time:.1} s, {gap:.0} m behind the aggressive one, \
             which braked at most {hardest:.1} m/s²"
        );
        assert!(gap > 0.0, "pulled out in front of it");
        assert!(hardest < 1.0);
    }

    /// The carriageway legs back from `last` (the way they're driven, one leading into the
    /// next) at least `back` before its start, ending with it, and where on the first one's
    /// lane that is; none if the carriageway ends before (near the map's edge).
    fn upstream(network: &Network, last: Leg, back: f32) -> Option<(Vec<Leg>, f32)> {
        let mut route = vec![last];
        let mut far = 0.0;
        while far < back {
            let node = network.start(route[0]);
            let before = (network.nodes[node as usize].edges.iter())
                .map(|&edge| Leg {
                    edge,
                    forward: network.edges[edge as usize].ends[1] == node,
                })
                .find(|&leg| {
                    leg.edge != route[0].edge
                        && network.legal(leg)
                        && network.edges[leg.edge as usize].carriageway
                })?;
            far += network.lane(before).length();
            route.insert(0, before);
        }
        let s = far - back;
        Some((route, s))
    }

    /// A driver along `route` from `s` along its first leg's lane, in lane `lane` there,
    /// with `temper`, going `speed`.
    fn on_carriageway(
        world: (&Shared, &Network, &Terrain),
        (route, s, lane): (&[Leg], f32, i8),
        temper: Temperament,
        speed: f32,
        seed: u64,
    ) -> TrafficCar {
        let (_, _, terrain) = world;
        let mut car = on_route(world, route, s, seed);
        let wheelbase = car.wheels.wheelbase;
        let driver = car.driver.as_mut().unwrap();
        driver.temper = temper;
        driver.speed = speed;
        driver.shifter.cruise(speed);
        driver.lanes = Some(motorway::Lanes::new(lane));
        let (front, direction) = driver.front(&driver.path);
        driver.rear = front - direction * wheelbase;
        let rear = driver.rear;
        car.place(terrain, front, rear, speed, 0.0);
        car
    }

    /// The first ramp onto a carriageway with a merge lane: the ramp's leg and the
    /// carriageway's leg it joins.
    fn a_merge(network: &Network) -> (Leg, Leg) {
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
        legs.filter(|&leg| network.legal(leg) && slip(network, leg))
            .find_map(|ramp| {
                let on = network.next(ramp).find(|&next| {
                    network.edges[next.edge as usize].carriageway && network.has_turn_lanes(next)
                })?;
                Some((ramp, on))
            })
            .expect("a ramp onto a merge lane")
    }

    /// A driver merging this slow waits for a gap (m/s).
    const WAITING: f32 = 3.0;

    /// What became of a driver coming up a ramp to a stream of drivers on the carriageway
    /// (in its right lane at `stream` m before where the ramp joins, all liking 120 km/h,
    /// keeping to that lane unless `polite`, then free to move over): how long it waited in the merge
    /// lane (slower than `WAITING`, s), how many crashed, how hard anyone on the carriageway braked (m/s²), and
    /// between which of the stream it ended up (how many are ahead of it once it's in),
    /// and whether any of the stream was in the left lane while it was merging.
    fn merging(stream: &[f32], polite: bool) -> (f32, usize, f32, usize, bool) {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (ramp, on) = a_merge(&network);
        let s = network.lane(ramp).length() - 60.0;
        let mut merger = on_route(world, &[ramp, on], s, 7);
        merger.driver.as_mut().unwrap().speed = 15.0;
        let speed = 120.0 / 3.6;
        let temper = Temperament::keen(speed / network::MOTORWAY);
        let mut cars = vec![merger];
        for (n, &back) in stream.iter().enumerate() {
            let (route, s) = upstream(&network, on, back).expect("a carriageway leading in");
            let mut car = on_carriageway(world, (&route, s, 0), temper, speed, 11 + n as u64);
            if !polite {
                car.driver.as_mut().unwrap().lanes.as_mut().unwrap().look = 1e9;
            }
            cars.push(car);
        }
        let (mut stood, mut crashed, mut hardest) = (0.0, 0, 0.0f32);
        let mut speeds: Vec<f32> = cars
            .iter()
            .map(|c| c.driver.as_ref().unwrap().speed)
            .collect();
        let (mut merged, mut moved) = (None, false);
        let dt = 1.0 / 60.0;
        for _ in 0..90 * 60 {
            crashed += step_all((&network, &terrain), &mut cars, &[], false, dt);
            for (k, car) in cars.iter().enumerate() {
                let Some(driver) = car.driver.as_ref() else {
                    continue;
                };
                if k > 0 && driver.lanes.is_some() {
                    hardest = hardest.max((speeds[k] - driver.speed) / dt);
                }
                speeds[k] = driver.speed;
            }
            let Some(driver) = cars[0].driver.as_ref() else {
                break;
            };
            let Some(lanes) = driver.lanes else {
                continue;
            };
            if lanes.merging && driver.speed < WAITING {
                stood += dt;
            }
            moved |= lanes.merging
                && (cars[1..].iter())
                    .filter_map(|c| c.driver.as_ref()?.lanes)
                    .any(|l| l.lane > 0);
            if lanes.lane == 0 && merged.is_none() {
                let mine = cars[0].body.position.xz();
                let heading = (cars[0].body.rotation * Vec3::NEG_Z).xz();
                let ahead = (cars[1..].iter())
                    .filter(|c| (c.body.position.xz() - mine).dot(heading) > 0.0)
                    .count();
                merged = Some(ahead);
            }
            if merged.is_some() && driver.lanes.is_some_and(|l| l.change.is_none()) {
                // Once in, a few seconds more for the others behind.
                if cars
                    .iter()
                    .all(|c| c.driver.as_ref().is_none_or(|d| d.speed > 5.0))
                {
                    break;
                }
            }
        }
        (stood, crashed, hardest, merged.expect("it merged"), moved)
    }

    /// A driver merges from the merge lane into a stream with gaps (one every 5.4 s) without
    /// stopping, and nobody brakes hard for it.
    #[test]
    fn a_driver_merges_into_a_stream_with_gaps() {
        let (stood, crashed, hardest, ahead, _) = merging(&[60.0, 240.0, 420.0, 600.0], false);
        println!(
            "waited {stood:.1} s, {crashed} crashed, the hardest braking {hardest:.1} m/s², \
             in behind {ahead}"
        );
        assert_eq!(crashed, 0);
        assert_eq!(stood, 0.0);
        assert!(ahead < 4, "into a gap");
        assert!(hardest < 3.0);
    }

    /// A polite driver coming up to one merging moves over to the left lane for it (the
    /// left lane being free).
    #[test]
    fn a_polite_driver_moves_over_for_one_merging() {
        let (_, crashed, _, ahead, moved) = merging(&[120.0], true);
        println!("moved over: {moved}, in behind {ahead}");
        assert_eq!(crashed, 0);
        assert!(moved);
    }

    /// With no gap in the stream (one every 1.6 s) a driver waits at the end of the merge
    /// lane and goes once the stream's by; nobody brakes hard for it.
    #[test]
    fn a_driver_waits_at_the_merge_lanes_end_for_a_gap() {
        let stream: Vec<f32> = (0..8).map(|k| 40.0 + 55.0 * k as f32).collect();
        let (stood, crashed, hardest, ahead, _) = merging(&stream, false);
        println!(
            "waited {stood:.1} s, {crashed} crashed, the hardest braking {hardest:.1} m/s², \
             in behind {ahead}"
        );
        assert_eq!(crashed, 0);
        assert!(stood > 0.0 && stood < 30.0, "waited {stood} s");
        assert_eq!(ahead, stream.len(), "behind the stream");
        assert!(hardest < 3.0);
    }

    /// A driver whose route leaves the motorway, coming along in the left lane, moves over
    /// to the right lane and into the exit lane in time (not at the last moment) and takes
    /// the ramp.
    #[test]
    fn a_driver_leaves_at_its_exit() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
        // (With 400 m of carriageway before it: not one near the map's edge.)
        let (ramp, (mut route, s)) = legs
            .filter(|&leg| network.legal(leg) && network.edges[leg.edge as usize].carriageway)
            .find_map(|leg| {
                let ramp = network.next(leg).find(|&next| slip(&network, next))?;
                Some((ramp, upstream(&network, leg, 400.0)?))
            })
            .expect("a carriageway with a ramp off it");
        route.push(ramp);
        let temper = Temperament::keen(1.0);
        let mut car = on_carriageway(world, (&route, s, 1), temper, 36.0, 4);
        let mut changes = Vec::new();
        let mut last = 1;
        let mut took = false;
        for _ in 0..60 * 60 {
            step_all(
                (&network, &terrain),
                std::slice::from_mut(&mut car),
                &[],
                false,
                1.0 / 60.0,
            );
            let Some(driver) = car.driver.as_ref() else {
                break;
            };
            if slip(&network, driver.route[0]) {
                took = true;
                break;
            }
            let lane = driver.lanes.map_or(last, |l| l.lane);
            if lane != last {
                // How far before the exit (where the route's ramp begins).
                let i = driver.route.iter().position(|&l| l == ramp).unwrap();
                changes.push((lane, driver.path.legs[i].0 - driver.along));
                last = lane;
            }
        }
        println!("lane changes (lane, m before the exit): {changes:?}");
        assert!(took, "took the ramp");
        assert_eq!(changes.iter().map(|c| c.0).collect::<Vec<_>>(), [0, -1]);
        assert!(changes.iter().all(|c| c.1 > 50.0), "in time");
    }

    /// Five minutes of mixed drivers on the motorway around the interchange: cars come in
    /// at both carriageways' ends at the map's edge (one every 3–9 s each way, in the right
    /// lane or the left where the right one's taken) and up the ramps (one every 15–45 s
    /// each), and go where they leave the map or off the ramps; wrecks go after 30 s.
    /// Nobody stands for good (gridlock), few crash; prints the mean speed in each lane.
    #[test]
    fn a_long_run_on_the_motorway() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let edges = &network.edges;
        let legs = || {
            (0..edges.len() as u32)
                .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
                .filter(|&leg| network.legal(leg))
        };
        // Where cars come in: the carriageways' legs nothing leads into (at the map's
        // edge), and the ramps onto a merge lane.
        let leads_in = |leg: Leg| {
            let node = network.start(leg);
            (network.nodes[node as usize].edges.iter()).any(|&e| {
                e != leg.edge
                    && [true, false].into_iter().any(|forward| {
                        let other = Leg { edge: e, forward };
                        network.legal(other) && network.end(other) == node
                    })
            })
        };
        let mut entries: Vec<(Leg, bool)> = legs()
            .filter(|&leg| edges[leg.edge as usize].carriageway && !leads_in(leg))
            .map(|leg| (leg, false))
            .collect();
        assert_eq!(entries.len(), 2, "the carriageways' ends");
        entries.extend(
            legs()
                .filter(|&leg| slip(&network, leg))
                .filter_map(|ramp| {
                    let on = network.next(ramp).next()?;
                    (edges[on.edge as usize].carriageway && network.has_turn_lanes(on))
                        .then_some((ramp, true))
                }),
        );
        let mut rng = Rng(4242);
        let mut next: Vec<f32> = entries.iter().map(|_| rng.next() * 5.0).collect();
        let mut cars: Vec<TrafficCar> = Vec::new();
        // Per car: aggressive, whether its crash was counted, how long it's stood (s), how
        // long since it crashed (s).
        let mut about: Vec<(bool, bool, f32, f32)> = Vec::new();
        let (mut came, mut crashes, mut wild_crashes, mut through, mut off) = (0, 0, 0, 0, 0);
        let mut longest: f32 = 0.0;
        let mut lane_speeds = [(0.0f64, 0u64); 3];
        let (mut steps, mut spent) = (0u64, std::time::Duration::ZERO);
        let dt = 1.0 / 60.0;
        for step in 0..300 * 60 {
            let time = step as f32 * dt;
            for (i, &(leg, ramp)) in entries.iter().enumerate() {
                if time < next[i] {
                    continue;
                }
                let temper = Temperament::roll(&mut rng);
                let speed = if ramp {
                    15.0
                } else {
                    temper.speed * network::MOTORWAY
                };
                let s = 20.0;
                let p = network.lane(leg).point(s);
                let room = |p: Vec2| {
                    cars.iter()
                        .all(|c| c.body.position.xz().distance(p) > SPAWN_TIME * speed)
                };
                // In the right lane, else the left one.
                let lanes: &[i8] = if ramp { &[0] } else { &[0, 1] };
                let Some(&lane) = lanes.iter().find(|&&lane| {
                    let left = network.across(leg, s);
                    let d = network.lane(leg).direction(s);
                    room(p + overtaking::left(d) * motorway::middle(&left, lane))
                }) else {
                    next[i] = time + 0.5;
                    continue;
                };
                let chassis = (rng.next() * catalogue.chassis.len() as f32) as usize;
                let chassis = chassis.min(catalogue.chassis.len() - 1);
                let seed = rng.0;
                let mut car = TrafficCar::new(world, chassis, 0, leg, s, temper, seed);
                if !ramp {
                    car = on_carriageway(world, (&[leg], s, lane), temper, speed, seed);
                    let driver = car.driver.as_mut().unwrap();
                    driver.shifter =
                        Shifter::new(Powertrain::factory(&catalogue, chassis), temper.eager);
                    driver.shifter.cruise(speed);
                }
                cars.push(car);
                about.push((temper.aggressive, false, 0.0, 0.0));
                came += 1;
                next[i] = time
                    + if ramp {
                        rng.range((15.0, 45.0))
                    } else {
                        rng.range((3.0, 9.0))
                    };
            }
            let started = std::time::Instant::now();
            step_all((&network, &terrain), &mut cars, &[], true, dt);
            spent += started.elapsed();
            steps += cars.len() as u64;
            let mut k = 0;
            while k < cars.len() {
                let car = &cars[k];
                let a = &mut about[k];
                if car.crashed && !a.1 {
                    a.1 = true;
                    crashes += 1;
                    wild_crashes += usize::from(a.0);
                }
                if car.crashed {
                    a.3 += dt;
                }
                let gone = car.gone || a.3 > 30.0;
                through += usize::from(car.gone);
                let left = car.driver.as_ref().is_some_and(|d| {
                    let leg = d.route[0];
                    !edges[leg.edge as usize].carriageway && !slip(&network, leg)
                });
                off += usize::from(left);
                if let Some(d) = car.driver.as_ref() {
                    a.2 = if d.speed < CRAWLING { a.2 + dt } else { 0.0 };
                    longest = longest.max(a.2);
                    if let Some(l) = d.lanes.filter(|l| l.change.is_none()) {
                        let i = (l.lane + 1).clamp(0, 2) as usize;
                        lane_speeds[i].0 += f64::from(d.speed);
                        lane_speeds[i].1 += 1;
                    }
                }
                if gone || left {
                    cars.swap_remove(k);
                    about.swap_remove(k);
                } else {
                    k += 1;
                }
            }
        }
        let mean = |(sum, n): (f64, u64)| (sum / n.max(1) as f64 * 3.6, n as f64 / 60.0);
        let [merge, right, left] = lane_speeds.map(mean);
        println!(
            "{came} cars came, {through} left the map, {off} drove off the ramps; {crashes} \
             crashed ({wild_crashes} aggressive); the longest anyone stood {longest:.1} s; \
             mean speeds: right lane {:.0} km/h ({:.0} car-s), left lane {:.0} ({:.0}), merge \
             and exit lanes {:.0} ({:.0}); {:.1} µs a car a step",
            right.0,
            right.1,
            left.0,
            left.1,
            merge.0,
            merge.1,
            spent.as_secs_f64() * 1e6 / steps as f64
        );
        // (The network ends short of the edge barricades, the exit in the north beyond.)
        assert!(came > 100 && through > 50 && off > 3);
        assert!(longest < 60.0, "someone stood {longest} s");
        assert!(crashes <= 4, "{crashes} crashed");
        assert!(right.1 > left.1, "keeping right");
    }

    /// A junction on a roundabout's ring in Gerach, a way into the ring there from a leg
    /// giving way, and a way along the ring it gives way to.
    fn a_roundabout_entry(network: &Network) -> (u32, usize, usize) {
        let ring = |leg: Leg| network.edges[leg.edge as usize].roundabout;
        (network.junctions.list.iter().enumerate())
            .find_map(|(j, junction)| {
                junction.conflicts.iter().find_map(|c| {
                    let y = c.yields?;
                    let (a, b) = (c.turns[y], c.turns[1 - y]);
                    let entrance = |t: usize| junction.entrances[junction.turns[t].entrance].leg;
                    let on = |t: usize| ring(*junction.turns[t].legs.last().unwrap());
                    (!ring(entrance(a)) && on(a) && ring(entrance(b)) && on(b))
                        .then_some((j as u32, a, b))
                })
            })
            .expect("a roundabout")
    }

    /// A driver coming into a roundabout waits while a stream of drivers goes round on the
    /// ring, none of whom waits; nobody touches anyone.
    #[test]
    fn coming_into_a_roundabout_gives_way_to_the_ring() {
        const STREAM: usize = 4;
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (j, into, along) = a_roundabout_entry(&network);
        let junction = &network.junctions.list[j as usize];
        let leg = junction.entrances[junction.turns[into].entrance].leg;
        let at = network.lane(leg).points.last().copied();
        let (entering, s) = through(&network, j, into, 40.0);
        let (ring, t) = through(&network, j, along, 60.0);
        let mut arrivals: Vec<(f32, Vec<Leg>, f32)> = (0..STREAM)
            .map(|k| (2.5 * k as f32, ring.clone(), t))
            .collect();
        arrivals.push((3.0, entering, s));
        let seen = at_junction(world, j, &arrivals, 60.0);
        let entered = seen.last().unwrap();
        let before = (seen[..STREAM].iter())
            .filter(|p| p.through.unwrap() < entered.through.unwrap())
            .count();
        println!("{before} on the ring went before the one coming in (at {at:?})");
        assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
        assert!(entered.held > 1.0, "waited: {entered:?}");
        assert!(
            seen[..STREAM].iter().all(|p| p.held == 0.0),
            "none waits on the ring"
        );
        assert!(before >= 2);
    }

    /// A driver alone goes into a roundabout, round it past a way out and out at the next:
    /// no indicator going in or round, the right one before its way out; on the ring at
    /// a roundabout's speed.
    #[test]
    fn a_driver_goes_round_a_roundabout_signalling_its_way_out() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let ring = |leg: Leg| network.edges[leg.edge as usize].roundabout;
        let (j, into, _) = a_roundabout_entry(&network);
        let (mut route, s) = through(&network, j, into, 60.0);
        // Round the ring past one way out, out at the next.
        let mut passed = 0;
        loop {
            let last = *route.last().unwrap();
            let ways: Vec<Leg> = network.next(last).collect();
            let out = ways.iter().find(|&&l| !ring(l));
            let on = ways.iter().find(|&&l| ring(l));
            match (out, on) {
                (Some(&out), _) if passed == 1 => {
                    route.push(out);
                    break;
                }
                (out, Some(&on)) => {
                    passed += usize::from(out.is_some());
                    route.push(on);
                }
                _ => panic!("the ring ends"),
            }
            assert!(route.len() < 30, "round the ring");
        }
        // And on a little.
        let exit = *route.last().unwrap();
        let after = network.next(exit).next().expect("a road on");
        route.push(after);
        let mut car = on_route(world, &route, s, 5);
        let seen = drive_along(world, &mut car, &[], |car| {
            car.driver.as_ref().unwrap().route[0] == after
        });
        assert_eq!(seen.last().unwrap().0, after, "got out");
        let last_ring = route[route.len() - 3];
        let first_ring = route.iter().position(|&l| ring(l)).unwrap();
        let entrance = route[first_ring - 1];
        let mut right = false;
        let (mut slowest, mut fastest) = (f32::INFINITY, 0.0f32);
        for &(leg, _, _, speed, indicators) in &seen {
            if ring(leg) {
                slowest = slowest.min(speed);
                fastest = fastest.max(speed);
            }
            if leg == last_ring {
                assert_ne!(indicators, [true, false], "never left");
                right |= indicators == [false, true];
            } else if leg == entrance || ring(leg) {
                assert_eq!(indicators, [false; 2], "none going in or round ({leg:?})");
            }
        }
        println!(
            "on the ring {:.0}–{:.0} km/h, {} legs",
            slowest * 3.6,
            fastest * 3.6,
            route.iter().filter(|&&l| ring(l)).count()
        );
        assert!(right, "signalled right before its way out");
        assert!(slowest > 15.0 / 3.6 && fastest < 50.0 / 3.6);
    }

    /// Drivers from every leg into Gerach's busiest signalled junction, one every 6 s from
    /// each for a minute, turning every way: nobody crosses the line on red (but in the
    /// all red just after amber), the lights hold some, every one gets through.
    #[test]
    fn traffic_lights_hold_drivers_on_red() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let (j, junction) = (network.junctions.list.iter().enumerate())
            .filter(|(_, j)| j.lights.is_some())
            .max_by_key(|(_, j)| j.entrances.len())
            .expect("a signalled junction");
        let lights = junction.lights.as_ref().unwrap();
        let mut arrivals = Vec::new();
        for k in 0..junction.entrances.len() {
            let turns: Vec<usize> = (0..junction.turns.len())
                .filter(|&t| {
                    let turn = &junction.turns[t];
                    turn.entrance == k
                        && turn.legs.last().unwrap().edge != junction.entrances[k].leg.edge
                })
                .collect();
            for n in 0..10 {
                let (route, s) = through(&network, j as u32, turns[n % turns.len()], 60.0);
                arrivals.push((6.0 * n as f32 + k as f32, route, s));
            }
        }
        let (mut last, mut on_red, mut held) = (
            std::collections::HashMap::new(),
            Vec::new(),
            std::collections::HashSet::new(),
        );
        let seen = at_junction_watched(world, j as u32, &arrivals, 150.0, |cars, clock| {
            for car in cars {
                let Some(driver) = &car.driver else { continue };
                let Some(c) = driver.crossings.iter().find(|c| c.junction == j as u32) else {
                    continue;
                };
                let entrance = junction.turns[c.turn].entrance;
                let wait = junction.entrances[entrance].wait;
                let overhang = car.hull.half.z - car.wheels.wheelbase / 2.0;
                let to_line = c.entry - wait - driver.along - overhang;
                let shown = lights.light(entrance, clock);
                if driver
                    .give
                    .is_some_and(|g| g.junction == j as u32 && g.held)
                {
                    held.insert(car.id);
                }
                let before = last.insert(car.id, to_line);
                if before.is_some_and(|b| b >= -COMMITTED) && to_line < -COMMITTED {
                    let late = lights.light(entrance, clock - f64::from(lights::ALL_RED));
                    if shown == lights::Light::Red && late == lights::Light::Red {
                        on_red.push((car.id, clock));
                    }
                }
            }
        });
        println!(
            "{} legs in, {} phases, a {:.0} s cycle; {} drivers, {} held",
            junction.entrances.len(),
            lights.greens.len(),
            lights.cycle(),
            seen.len(),
            held.len()
        );
        let longest = (seen.iter())
            .map(|p| p.through.map_or(f32::INFINITY, |t| t - p.came))
            .fold(0.0, f32::max);
        println!("the longest from 60 m before to through {longest:.0} s");
        assert!(on_red.is_empty(), "crossed on red: {on_red:?}");
        assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
        assert!(longest < 2.0 * lights.cycle(), "{longest} s");
        assert!(held.len() >= seen.len() / 4, "the lights held some");
    }
}
