//! What players and the server say to each other.
//!
//! A client says hello (protocol version, the map's fingerprint, the player's name and
//! password), then sends the driver's input in every simulation step (unreliably, each with
//! the few before it): the server drives every player's car from those and sends each
//! player its own car's state (`Yours`), which their game takes up where it predicted it
//! differently. What's asked of shops (works, buying, filling up) are requests the server
//! checks. The server welcomes it (or refuses it) and
//! tells it where the shops and events are (its own lists, separate from the map), then
//! tells everyone who joins and leaves, and sends each player the states of the cars near
//! them, the nearer the more often, with their looks before the first state and after
//! every change, the name a car shows, if any, and when a car is out of range or gone. Every car is sent alike, the traffic's
//! and the other players' (numbered by one counter, never by the player), so nothing on
//! the wire tells them apart but the names the server chooses to show.
//! About once a second it also sends where the other players are for the map, as many of
//! them as the server's settings show, and every two seconds everyone's ping. If the
//! server has chat on (it says so in its welcome), players' chat messages go to everyone,
//! with the server's own lines (who joined and left) among them.

use bevy::prelude::*;

use super::wire::{Blob, Reader, Wire, fields, tagged};
use crate::audio::{EngineCharacter, EngineRun, ExhaustSound};
use crate::car::{DriverInput, Taken};
use crate::catalogue::Shared;
use crate::chassis::{CarBuild, FACTORY_TOE};
use crate::dyno::rollers::{DynoAsk, DynoSaid};
use crate::events::Listed;
use crate::events::view::Rgba;
use crate::fitting::Work;
use crate::heli::HeliPose;
use crate::looks::{AxleLooks, Lamps, Looks, Motion, Rig, RigAxle, WheelMotion};
use crate::owned::{OwnedView, Stash};
use crate::physics::collision::Obb;
use crate::physics::suspension::ArmGeometry;
use crate::shops::Shop;
use crate::spec::CarSpec;
use crate::trade::{Market, Stock, Trade};
use crate::wheels::{Rim, TireSize, Wheel};

/// Changes whenever the messages do: a client and server must agree on it.
pub const PROTOCOL: u32 = 217;

/// A player, numbered by the server.
pub type PlayerId = u32;

/// A car the server sends: a traffic car or a player's, numbered by the server (not by
/// the player: which car is whose isn't said).
pub type CarId = u32;

/// The name a car shows over it, and its colour: white, but where an event's round says
/// otherwise (an infected car's red).
#[derive(Clone, Debug, PartialEq)]
pub struct NameTag {
    pub name: String,
    pub color: Rgba,
}

impl NameTag {
    /// `name` in white.
    pub fn white(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            color: Rgba::WHITE,
        }
    }
}

/// The `from` of the server's own chat lines (players are numbered from 1).
pub const SERVER: PlayerId = 0;
/// The longest chat message (characters).
pub const CHAT_LENGTH: usize = 200;

/// A chat message as it's passed on: one line (control characters such as line breaks
/// made spaces), trimmed, at most `CHAT_LENGTH` characters; nothing if that leaves nothing.
pub fn clean_chat(text: &str) -> Option<String> {
    let line: String = (text.chars())
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line: String = line.trim().chars().take(CHAT_LENGTH).collect();
    let line = line.trim_end().to_string();
    (!line.is_empty()).then_some(line)
}

/// Client to server.
#[derive(Clone, Debug, PartialEq)]
pub enum ToServer {
    /// Joining: the game's protocol and map, and who's joining (an account's name and
    /// password; a guest's name without one). On a map other than the server's, it's
    /// answered with `MapIs`; the game then says hello again on the server's map. Its
    /// layout must stay as it is: an old game's hello must still be read, to be told to
    /// update.
    Hello {
        protocol: u32,
        map: u64,
        name: String,
        password: String,
    },
    /// A chat message for everyone.
    Chat(String),
    /// Into the event at this place in the list (stopped on its marker): answered with
    /// what we're shown of it (`ToClient::EventView`: its lobby, or a question first).
    EnterEvent(u16),
    /// Out of the event we're in (its lobby, its round, its question).
    LeaveEvent,
    /// Request `id`: works done to our car at the shop it's at (see `fitting`), all or
    /// none; answered with the car (`YourCar`), what we own and why it wasn't done, if it
    /// wasn't (`Owned`), then `Done`.
    Work { id: u32, works: Vec<Work> },
    /// A car from the car dealer we're at: the catalogue's trim `trim`; the car we drove
    /// goes into the garage, or is traded in (gone, with what's in its trunk).
    Buy { trim: u16, trade_in: bool },
    /// The maps of the engine whose hardware has `fingerprint` (`maps::fingerprint`), if
    /// the server has them (a factory engine's).
    Maps { fingerprint: u64 },
    /// The body model with `fingerprint` (a chassis' `Body::model`).
    Model { fingerprint: u64 },
    /// The driver's input in the simulation steps up to `last`, the latest last (the
    /// last few each time, so a lost message loses nothing).
    Inputs { last: u32, inputs: Vec<DriverInput> },
    /// `litres` of gas station grade `grade` (`gas::GRADES`) pumped into our car (taken
    /// only where it's stopped at a gas station).
    Fill { grade: u8, litres: f32 },
    /// Our car put somewhere: its whole state (`snapshot`). Only for screenshots: taken
    /// only by a server that trusts placements (`Server::trust_placements`).
    Put { state: Vec<u8> },
    /// Our car built anew of `spec`, whatever a shop would say to it. Only for screenshots
    /// and tests (a dev tool, never the game): taken only by a server that trusts placements
    /// (`Server::trust_placements`), as `Put`.
    PutSpec { spec: Box<CarSpec> },
    /// Something done with what we own: a part loaded or unloaded, shipped, another car
    /// driven (see `owned`).
    Stash(Stash),
    /// The special rescue: our car (one that can't drive) carried to the shop `to` (its
    /// place in the list: a gas station or a parts shop).
    Rescue { to: u16 },
    /// Something asked of the shop that trades we're at (see `trade`): answered with what
    /// it has (`Stock`) and what we own (`Owned`).
    Trade(Trade),
    /// Still here: sent every second.
    Here,
    /// Piece `index` of the server's map file (after `MapIs`, before being let in).
    MapPiece { index: u32 },
    /// A tune of ours saved or deleted (answered with `Tunes`).
    Tune(crate::tunes::TuneAct),
    /// A new tune on our car's programmable ECU from the laptop in it, the car driving on
    /// (answered with `Retuned`).
    LaptopTune(Box<crate::physics::engine::ecu::Ecu>),
    /// About our ECU logs (see `logs`): answered with `Logging`.
    Log(crate::logs::LogAsk),
    /// The maps of our car's engine built of `parts` (only set otherwise: the dyno's
    /// trial), baked if need be (see `trials`): answered with `BakedFor`.
    BakeFor {
        parts: crate::physics::engine::parts::Parts,
    },
    /// A run of our car on the dyno it's stopped at, with us in its room, or something
    /// about the run under way (see `dyno::rollers`): the server runs its car on the
    /// rollers and answers a run asked for with `ToClient::Dyno`.
    Dyno(DynoAsk),
    /// Watch that player drive from now on (none: back to our own car). The server
    /// answers with `ToClient::Following`, and while we watch it holds our car (brakes on,
    /// as nobody's at the wheel) and sends us the cars around theirs.
    Follow { player: Option<PlayerId> },
    /// Something done in the event view's menus (`events::view`): handed to the game of
    /// the round we're in.
    EventAct(crate::events::view::MenuAct),
}

/// Server to client.
#[derive(Clone, Debug, PartialEq)]
pub enum ToClient {
    Welcome {
        you: PlayerId,
        /// Our car's number (the server sends our own car's state like any other while it
        /// has it, see `Yours::taken`).
        car: CarId,
        /// Whether the server has chat on.
        chat: bool,
    },
    Refused(String),
    /// The server's map, as the answer to a hello on another: its fingerprint (the baked
    /// file's hash, `terrain::fingerprint`), its size in bytes, and the size of the pieces
    /// it's sent in (`ToServer::MapPiece`; the last one shorter; 0 and 0 for a server
    /// that doesn't send it), and where its split files are fetched from over HTTP (the
    /// server's `--map-url`: absolute, or a path on the server's host; empty: nowhere, the
    /// file comes in pieces). See `net::map_stream`.
    MapIs {
        fingerprint: u64,
        size: u32,
        piece: u32,
        url: String,
    },
    /// Piece `index` of the server's map file.
    MapPiece {
        index: u32,
        bytes: Blob,
    },
    /// A player there, or come (an AI player, `ai`: a race's AI driver or a drag race's
    /// opponent, while it's racing; not one to list with the players).
    Joined {
        id: PlayerId,
        name: String,
        ai: bool,
    },
    Left {
        id: PlayerId,
    },
    Looks {
        car: CarId,
        looks: Box<Looks>,
    },
    /// What a car that isn't a catalogue car (a lorry) looks like, in its `Looks`' place.
    Rig {
        car: CarId,
        rig: Box<Rig>,
    },
    /// Where cars are and how they move.
    Cars(Vec<(CarId, CarState)>),
    /// The name a car shows over it from now on, or none.
    Tag {
        car: CarId,
        tag: Option<NameTag>,
    },
    /// The colour a car's paint is mixed with from now on (its alpha: how much), or none:
    /// what an event's round says (an infected car's), for every car near and our own.
    Tint {
        car: CarId,
        tint: Option<Rgba>,
    },
    /// A car out of range, or gone altogether.
    Gone {
        car: CarId,
    },
    /// Other players to show on the map (a player missing from every message for a while
    /// is no longer shown).
    Map(Vec<MapPlayer>),
    /// Every player's round trip to the server (ms), ours too.
    Pings(Vec<(PlayerId, u16)>),
    /// The server's game clock as it reads now (see `daytime`): on joining, and every
    /// `daytime::TELL_EVERY` after.
    Clock(super::daytime::Reading),
    /// What the trains look like (see `crate::rail`), told with the clock: where they are
    /// is the clock's alone.
    Train(crate::rail::TrainLooks),
    /// A chat line from a player (ours too, back from the server) or the server (`SERVER`).
    Chat {
        from: PlayerId,
        text: String,
    },
    /// The shops on the map, told after the welcome.
    Shops(Vec<Shop>),
    /// The events on the map, told after the shops: their markers.
    Events(Vec<Listed>),
    /// Who's in which event's round (its place in the list), everyone; whenever it changes.
    Busy(Vec<(PlayerId, u16)>),
    /// Where the helicopter over the hunted is, to everyone in a car hunt's running
    /// round, wherever they are, a few times a second.
    Heli(HeliPose),
    /// How many simulation steps before the server needed them our inputs came lately (at
    /// the least; negative: too late), a few times a second.
    Pace {
        early: i16,
    },
    /// Our car's whole state as the server drives it, ten times a second, and at once
    /// when the server moved it.
    Yours(Yours),
    /// What cars and parts there are, told after the welcome: every car is built from it.
    Catalogue(Shared),
    /// Our car is now built as this (on joining, lent for a round or given back, bought);
    /// its state comes in `Yours`.
    YourCar(Box<CarSpec>),
    /// The engine maps asked for (`maps::EngineMaps::to_text`, zlib-compressed), or none
    /// if the server hasn't got them.
    Maps {
        fingerprint: u64,
        text: Option<Blob>,
    },
    /// The body model asked for (its text, zlib-compressed), or none if the server hasn't
    /// got it.
    Model {
        fingerprint: u64,
        text: Option<Blob>,
    },
    /// Our car's ECU as it is now, after a tune from the laptop (`ToServer::LaptopTune`):
    /// the new one, or the one it had and why not.
    Retuned {
        ecu: Box<crate::physics::engine::ecu::Ecu>,
        why: Option<String>,
    },
    /// What we own besides the car we drive, after joining and whenever it changes; and
    /// why something we asked (`ToServer::Stash`, `Work`) wasn't done, if it wasn't.
    Owned {
        owned: Box<OwnedView>,
        why: Option<String>,
    },
    /// Our request `id` (`ToServer::Work`) is answered: the `YourCar` before it is
    /// the car as it is now.
    Done {
        id: u32,
    },
    /// What the shop that trades we're at has, after we asked (`ToServer::Trade`).
    Stock(Box<Stock>),
    /// We have no car (come back without one): our game drops it and puts us in the hall
    /// of the garage park `garage` (its place in the shops), saying `said`, to pick a car
    /// to drive out in. Over once a car comes (`YourCar`).
    Carless {
        garage: u16,
        said: String,
    },
    /// The offers at the marketplace, after we asked or changed something there.
    Market(Box<Market>),
    /// Our saved tunes, all of them (on joining, and after each change).
    Tunes(Vec<crate::tunes::Tune>),
    /// Where our ECU logs are: recording, the one not saved yet, what's to be said (after
    /// each change).
    Logging(crate::logs::LogStatus),
    /// Piece `index` of our saved log `id` (`logs::PIECE` bytes, the last shorter), and
    /// the whole log's size in bytes (0: there's no such log).
    LogPiece {
        id: i64,
        index: u32,
        size: u32,
        bytes: Blob,
    },
    /// The maps asked for by `BakeFor` (as `Maps` sends them), for the hardware with
    /// `fingerprint`; or none and why the server won't bake them.
    BakedFor {
        fingerprint: u64,
        text: Option<Blob>,
        why: String,
    },
    /// The answer to a run asked of the dyno (`ToServer::Dyno`): started, from which state
    /// of our car, or why not.
    Dyno(DynoSaid),
    /// Whom we watch from now on (`ToServer::Follow`) and their car, or nobody (then
    /// `car` means nothing) and why, if it wasn't our own wish: refused, or over (they
    /// left, we went into a round).
    Following {
        player: Option<PlayerId>,
        car: CarId,
        why: String,
    },
    /// Player `by` began (`on`) or stopped watching us.
    Watched {
        by: PlayerId,
        on: bool,
    },
    /// What we're shown of the event round we're in (`events::view`), whenever it
    /// changes; none once we're in none.
    EventView(Option<Box<crate::events::view::View>>),
}

/// A player's car's whole state as the server drives it: after their step `step`, which
/// ended at `time` on the server's clock (the clock every car's state is stamped on: the
/// player's game shows the other cars as of each of its steps by it), with how many times it had started or
/// moved the car itself; and, while the server has the car, why (the rescue helicopter
/// carrying it, with what to tell the player; held while they watch another): their game
/// then doesn't drive it, it shows it as the server sends it to everyone (`Cars`), until
/// it's given back as a move.
#[derive(Clone, Debug, PartialEq)]
pub struct Yours {
    pub step: u32,
    pub time: f64,
    pub moved: u32,
    pub taken: Option<Taken>,
    pub state: Vec<u8>,
}

impl ToServer {
    /// Whether it must arrive (else a newer one will do).
    pub fn reliable(&self) -> bool {
        !matches!(self, ToServer::Inputs { .. })
    }
}

impl ToClient {
    /// The first byte of a `Looks` message.
    pub const LOOKS: u8 = 4;
    /// The first byte of a `Catalogue` message.
    pub const CATALOGUE: u8 = 18;

    pub fn reliable(&self) -> bool {
        !matches!(
            self,
            ToClient::Cars(_)
                | ToClient::Map(_)
                | ToClient::Pings(_)
                | ToClient::Heli(_)
                | ToClient::Pace { .. }
                | ToClient::Yours(_)
        )
    }
}

/// Where a car is and how it moves, at `time` on the server's clock (s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarState {
    pub time: f64,
    /// The chassis frame (the centre of mass) and its velocities.
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub motion: Motion,
    /// A ghost: stopped at a shop (or just left one), nothing collides with it.
    pub ghost: bool,
    /// Nobody drives it, the server moves it (its rescue helicopter has it): nothing a
    /// game does changes where it goes, so games show it as it went, a little late
    /// (between states), rather than guessing ahead.
    pub scripted: bool,
    /// The rescue helicopter that's coming for the car, carrying it or flying off (its
    /// time on the same clock as the state's).
    pub heli: Option<HeliPose>,
}

/// Another player's car on the map: where it is and goes (xz, on the ground), which way
/// it points and its paint (in the catalogue's `paints`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapPlayer {
    pub id: PlayerId,
    pub position: Vec2,
    pub velocity: Vec2,
    /// A unit vector.
    pub forward: Vec2,
    pub paint: usize,
}

impl Wire for MapPlayer {
    fn put(&self, out: &mut Vec<u8>) {
        self.id.put(out);
        self.position.put(out);
        self.velocity.put(out);
        self.forward.put(out);
        self.paint.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let player = Self {
            id: r.get()?,
            position: r.get()?,
            velocity: r.get()?,
            forward: r.get::<Vec2>()?.normalize_or(Vec2::NEG_Y),
            paint: r.get()?,
        };
        // A paint the catalogue doesn't have: the first one.
        let paints = r.catalogue().map_or(0, |catalogue| catalogue.paints.len());
        Some(Self {
            paint: if player.paint < paints {
                player.paint
            } else {
                0
            },
            ..player
        })
    }
}

tagged!(ToServer {
    0 => Hello { protocol, map, name, password },
    3 => Chat(text),
    4 => EnterEvent(event),
    6 => Inputs { last, inputs },
    7 => Fill { grade, litres },
    8 => Put { state },
    9 => Buy { trim, trade_in },
    10 => Maps { fingerprint },
    11 => Stash(stash),
    12 => Rescue { to },
    13 => Work { id, works: crate::fitting::read_works },
    14 => Trade(trade),
    15 => Here,
    16 => Tune(act),
    17 => Model { fingerprint },
    18 => MapPiece { index },
    19 => Log(ask),
    20 => BakeFor { parts },
    22 => Dyno(ask),
    23 => PutSpec { spec },
    24 => Follow { player },
    25 => EventAct(act),
    26 => LeaveEvent,
    27 => LaptopTune(ecu),
});

// (`LOOKS` and `CATALOGUE` are 4 and 18.)
tagged!(ToClient {
    0 => Welcome { you, car, chat },
    1 => Refused(why),
    2 => Joined { id, name, ai },
    3 => Left { id },
    4 => Looks { car, looks },
    5 => Cars(cars),
    6 => Tag { car, tag },
    7 => Map(players),
    8 => Pings(pings),
    9 => Chat { from, text },
    10 => Gone { car },
    11 => Shops(shops),
    12 => Events(events),
    14 => Busy(busy),
    15 => Heli(pose),
    16 => Pace { early },
    17 => Yours(yours),
    18 => Catalogue(catalogue),
    19 => YourCar(spec),
    20 => Maps { fingerprint, text },
    21 => Owned { owned, why },
    22 => Done { id },
    23 => Stock(stock),
    24 => Market(market),
    26 => Carless { garage, said },
    28 => Tunes(tunes),
    29 => Model { fingerprint, text },
    30 => MapIs { fingerprint, size, piece, url },
    31 => MapPiece { index, bytes },
    32 => Logging(status),
    33 => LogPiece { id, index, size, bytes },
    34 => BakedFor { fingerprint, text, why },
    37 => Dyno(said),
    38 => Following { player, car, why },
    39 => Watched { by, on },
    40 => EventView(view),
    41 => Retuned { ecu, why },
    42 => Clock(reading),
    43 => Rig { car, rig },
    44 => Train(looks),
    45 => Tint { car, tint },
});

fields!(NameTag { name, color });
fields!(Yours {
    step,
    time,
    moved,
    taken,
    state
});

tagged!(Taken {
    0 => Rescued(notice),
    1 => Held,
});

fields!(CarState {
    time,
    position,
    rotation,
    velocity,
    angular_velocity,
    motion,
    ghost,
    scripted,
    heli,
});

fields!(HeliPose {
    time,
    position,
    velocity,
    rotation,
    cable,
    hooked,
} check |pose| pose.cable >= 0.0 && pose.cable < 100.0);

/// The wheels, the engine, then the lamps' and the horn's bits (`Lamps::bits`) in the low
/// byte of a `u16`, which wheels are flat (a bit each) in the high one.
impl Wire for Motion {
    fn put(&self, out: &mut Vec<u8>) {
        self.wheels.put(out);
        self.engine.put(out);
        let flats = (self.wheels.iter().enumerate()).fold(0u16, |bits, (i, wheel)| {
            bits | u16::from(wheel.flat) << (8 + i)
        });
        (u16::from(self.lamps.bits()) | flats).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let mut wheels: [WheelMotion; 4] = r.get()?;
        let engine = r.get()?;
        let bits: u16 = r.get()?;
        for (i, wheel) in wheels.iter_mut().enumerate() {
            wheel.flat = bits & 1 << (8 + i) != 0;
        }
        Some(Self {
            wheels,
            engine,
            lamps: Lamps::from_bits(bits as u8),
        })
    }
}

/// The lamps as a byte.
impl Wire for Lamps {
    fn put(&self, out: &mut Vec<u8>) {
        self.bits().put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Lamps::from_bits(r.get()?))
    }
}

/// (`flat` goes with the other wheels', in `Motion`'s byte.)
impl Wire for WheelMotion {
    fn put(&self, out: &mut Vec<u8>) {
        self.theta.put(out);
        self.steer.put(out);
        self.spin.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            theta: r.get()?,
            steer: r.get()?,
            spin: r.get()?,
            flat: false,
        })
    }
}

/// The numbers, then the dead cylinders' bits, whether it runs and whether its ignition is
/// cut in one `u16` (a state's bytes count: `a_state_is_small`).
impl Wire for EngineRun {
    fn put(&self, out: &mut Vec<u8>) {
        self.rpm.put(out);
        self.fill.put(out);
        self.turbo_speed.put(out);
        self.diverted.put(out);
        let bits = (self.dead & DEAD_BITS)
            | u16::from(self.running) << RUNNING_BIT
            | u16::from(self.cut) << CUT_BIT;
        bits.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let rpm = r.get()?;
        // How full the cylinders get: up to 4; air let out: up to 10 kg/s.
        let fill = r.get::<f32>()?.clamp(0.0, 4.0);
        let turbo_speed = r.get()?;
        let diverted = r.get::<f32>()?.clamp(0.0, 10.0);
        let bits: u16 = r.get()?;
        Some(Self {
            running: bits & 1 << RUNNING_BIT != 0,
            rpm,
            fill,
            turbo_speed,
            diverted,
            dead: bits & DEAD_BITS,
            cut: bits & 1 << CUT_BIT != 0,
        })
    }
}

/// `EngineRun`'s bits: a dead cylinder's each (only those an engine can have), then
/// whether it runs, then whether its ignition is cut.
const DEAD_BITS: u16 = (1 << crate::physics::engine::damage::MAX_CYLINDERS) - 1;
const RUNNING_BIT: u16 = crate::physics::engine::damage::MAX_CYLINDERS as u16;
const CUT_BIT: u16 = RUNNING_BIT + 1;

// Looks are checked when read: catalogue indices in range and sizes that make sense,
// since they're turned into meshes and sound.
fields!(Looks {
    build,
    car,
    body_offset,
    axles,
    engine,
    hull,
    mass,
    inertia,
} check |looks| {
    let sane = |x: f32, low: f32, high: f32| (low..=high).contains(&x);
    sane(looks.body_offset.length(), 0.0, 5.0)
        && looks.axles.iter().all(|a| {
            sane(a.z.abs(), 0.0, 5.0)
                && sane(a.radius, 0.1, 1.0)
                && [
                    a.geometry.lower_pivot,
                    a.geometry.lower_ball,
                    a.geometry.upper_pivot,
                    a.geometry.upper_ball,
                    a.geometry.wheel_center,
                    a.geometry.spring_top,
                ]
                .iter()
                .all(|p| sane(p.length(), 0.0, 3.0))
        })
        && sane(looks.hull.half.max_element(), 0.1, 10.0)
        && sane(looks.mass, 100.0, 10_000.0)
        && sane(looks.inertia.min_element(), 1.0, 100_000.0)
        && sane(looks.engine.turbo_limit, 0.0, 1e5)
        && sane(looks.engine.displacement, 1e-4, 0.02)
});

impl Wire for CarBuild {
    fn put(&self, out: &mut Vec<u8>) {
        self.chassis.put(out);
        self.paint.put(out);
        self.gearbox.put(out);
        self.clutch.put(out);
        self.final_drive.put(out);
        self.suspension.put(out);
        self.bars.put(out);
        self.wheels.put(out);
        self.camber.put(out);
        self.pressure.put(out);
        self.rear_bay.put(out);
        self.deadening.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let catalogue = r.catalogue()?;
        let build = Self {
            catalogue: catalogue.clone(),
            chassis: r.get()?,
            paint: r.get()?,
            gearbox: r.get()?,
            clutch: r.get()?,
            final_drive: r.get()?,
            suspension: r.get()?,
            bars: r.get()?,
            wheels: r.get()?,
            camber: r.get()?,
            pressure: r.get()?,
            // Not sent: nobody else sees them.
            toe: FACTORY_TOE,
            brake_force: 1.0,
            brake_balance: 0.0,
            ride_height: [0.0; 2],
            wing: 0.0,
            rear_bay: r.get()?,
            deadening: r.get::<f32>()?.clamp(0.0, 1.0),
            // Not sent: the geometry others draw has the caster (`AxleLooks`).
            caster: 0.0,
            plates: None,
            dampers: [None; 2],
        };
        let chassis = catalogue.chassis.get(build.chassis)?;
        let fine = build.paint < catalogue.paints.len()
            && build.gearbox < catalogue.gearboxes.len()
            && build.clutch < catalogue.clutches.len()
            && build.suspension < catalogue.suspensions.len()
            && build.rear_bay.is_none_or(|d| {
                (catalogue.defs.get(d)).is_some_and(|def| {
                    matches!(def.does, crate::items::Does::EngineSubframe(_))
                        && crate::items::chassis_for(catalogue, def) == Some(build.chassis)
                })
            })
            && (0..2).all(|i| build.bars[i] < chassis.bars[i].sizes.len())
            && build.wheels.iter().all(|w| {
                w.compound < catalogue.compounds.len()
                    && (10..=24).contains(&w.rim.diameter)
                    && (100..=1000).contains(&w.tire.width)
                    && (20..=90).contains(&w.tire.aspect)
            });
        fine.then_some(build)
    }
}

fields!(Wheel {
    rim,
    tire,
    compound
});
fields!(Rim { diameter, width });
fields!(TireSize { width, aspect, rim });

fields!(AxleLooks {
    geometry,
    z,
    radius
});

fields!(ArmGeometry {
    lower_pivot,
    lower_ball,
    upper_pivot,
    upper_ball,
    wheel_center,
    spring_top,
    spring_arm_fraction,
    static_camber,
    static_toe,
    linkage,
    arm_axis: unit,
    arm_pivot_z,
    caster,
    kingpin_z,
    side_swing,
    side_centre,
    ride,
    toe_gain,
    compliance_steer,
    compliance_camber,
    recession,
    recession_steer,
});

/// A direction, made a unit vector (a zero one is refused).
fn unit(r: &mut Reader) -> Option<Vec3> {
    r.get::<Vec3>()?.try_normalize()
}

impl Wire for EngineCharacter {
    fn put(&self, out: &mut Vec<u8>) {
        self.layout.put(out);
        self.exhaust.muffle.put(out);
        self.exhaust.bore.put(out);
        self.exhaust.header.put(out);
        self.exhaust.turbine.put(out);
        (self.exhaust.turbos as u8).put(out);
        (self.exhaust.vented > 0.5).put(out);
        (self.exhaust.carburetted > 0.5).put(out);
        (self.exhaust.surges > 0.5).put(out);
        (self.exhaust.diesel > 0.5).put(out);
        self.turbo_limit.put(out);
        self.displacement.put(out);
        self.whine.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let layout = r.get()?;
        let exhaust = ExhaustSound {
            muffle: r.get::<f32>()?.clamp(0.0, 1.0),
            bore: r.get::<f32>()?.clamp(0.3, 3.0),
            header: r.get::<f32>()?.clamp(20.0, 2000.0),
            turbine: r.get::<f32>()?.clamp(0.0, 1.0),
            turbos: f32::from(r.get::<u8>()?.min(12)),
            vented: if r.get::<bool>()? { 1.0 } else { 0.0 },
            carburetted: if r.get::<bool>()? { 1.0 } else { 0.0 },
            surges: if r.get::<bool>()? { 1.0 } else { 0.0 },
            diesel: if r.get::<bool>()? { 1.0 } else { 0.0 },
        };
        Some(Self {
            layout,
            exhaust,
            turbo_limit: r.get()?,
            displacement: r.get()?,
            whine: r.get::<f32>()?.clamp(0.0, 100.0),
        })
    }
}

fields!(Obb { center, axes, half });

// A rig is checked as looks are: sizes that make sense (a lorry's), since it's turned
// into meshes and sound.
fields!(Rig {
    model,
    paint,
    body_offset,
    axles,
    engine,
    hull,
    mass,
    inertia,
} check |rig| {
    let sane = |x: f32, low: f32, high: f32| (low..=high).contains(&x);
    sane(rig.body_offset.length(), 0.0, 10.0)
        && rig.axles.len() <= 8
        && rig.axles.iter().all(|a| {
            sane(a.z.abs(), 0.0, 15.0)
                && sane(a.track, 0.5, 3.0)
                && sane(a.radius, 0.1, 1.0)
                && sane(a.width, 0.05, 1.0)
        })
        && sane(rig.hull.half.max_element(), 0.1, 15.0)
        && sane(rig.mass, 100.0, 60_000.0)
        && sane(rig.inertia.min_element(), 1.0, 5e6)
        && sane(rig.inertia.max_element(), 1.0, 5e6)
        && sane(rig.engine.turbo_limit, 0.0, 1e5)
        && sane(rig.engine.displacement, 1e-4, 0.02)
});

fields!(RigAxle {
    z,
    track,
    radius,
    width,
    twin,
    steered
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::net::wire::encode;

    /// Reads a message with cars of the built-in catalogue.
    fn decode<T: Wire>(bytes: &[u8]) -> Option<T> {
        crate::net::wire::decode_with(bytes, Some(&crate::catalogue::builtin()))
    }

    #[test]
    fn every_factory_car_looks_the_same_after_the_trip() {
        for chassis in 0..crate::catalogue::builtin().chassis.len() {
            let mut looks = Looks::of(&CarSetup::factory(chassis, 0));
            // Not sent (the formula car leaves the factory with its wing at 6°): the
            // wing's knob in the tree is what's drawn.
            looks.build.wing = 0.0;
            // Nor the springs' ride height (a hot trim leaves the factory lowered).
            looks.build.ride_height = [0.0; 2];
            let reply = ToClient::Looks {
                car: 3,
                looks: Box::new(looks),
            };
            assert_eq!(decode::<ToClient>(&encode(&reply)), Some(reply));
        }
    }

    #[test]
    fn the_rigs_come_through() {
        for (name, rig) in crate::traffic::rigs() {
            let reply = ToClient::Rig {
                car: 5,
                rig: Box::new(rig),
            };
            assert_eq!(decode::<ToClient>(&encode(&reply)), Some(reply), "{name}");
        }
    }

    #[test]
    fn a_state_is_small() {
        let state = CarState {
            time: 12.5,
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(0.3),
            velocity: Vec3::X,
            angular_velocity: Vec3::Y,
            motion: Motion::default(),
            ghost: true,
            scripted: false,
            heli: None,
        };
        let message = ToClient::Cars(vec![(7, state)]);
        let bytes = encode(&message);
        assert!(bytes.len() < 140, "{} bytes", bytes.len());
        assert_eq!(decode::<ToClient>(&bytes), Some(message));
        // With a helicopter coming for it.
        let heli = HeliPose {
            time: 12.4,
            position: Vec3::new(4.0, 60.0, -3.0),
            velocity: Vec3::X * 20.0,
            rotation: Quat::from_rotation_y(1.0),
            cable: 11.5,
            hooked: true,
        };
        let state = CarState {
            heli: Some(heli),
            ..state
        };
        let message = ToClient::Cars(vec![(7, state)]);
        let bytes = encode(&message);
        assert!(bytes.len() < 192, "{} bytes", bytes.len());
        assert_eq!(decode::<ToClient>(&bytes), Some(message));
        let message = ToClient::Heli(heli);
        assert_eq!(decode::<ToClient>(&encode(&message)), Some(message));
    }

    #[test]
    fn tags_come_through() {
        let red = NameTag {
            name: "Anna".into(),
            color: Rgba::rgb(255, 0, 0),
        };
        for tag in [Some(red), Some(NameTag::white("Ben")), None] {
            let message = ToClient::Tag { car: 7, tag };
            assert_eq!(decode::<ToClient>(&encode(&message)), Some(message));
        }
    }

    #[test]
    fn a_body_model_comes_through_and_is_kept() {
        // As the server sends it (`server.rs`) and the client takes it (`client.rs`).
        let (_, text) = crate::catalogue::models::all().next().unwrap();
        let fingerprint = crate::body::model::fingerprint(text);
        let ask = ToServer::Model { fingerprint };
        assert_eq!(decode::<ToServer>(&encode(&ask)), Some(ask));
        let packed = crate::physics::engine::store::pack(text);
        assert!(packed.len() < text.len() / 2, "{} bytes", packed.len());
        let reply = ToClient::Model {
            fingerprint,
            text: Some(Blob(packed)),
        };
        let Some(ToClient::Model {
            text: Some(blob), ..
        }) = decode::<ToClient>(&encode(&reply))
        else {
            panic!("didn't come through");
        };
        let text = crate::physics::engine::store::unpack(&blob.0).unwrap();
        assert_eq!(crate::body::Model::keep(fingerprint, &text), Ok(()));
    }

    #[test]
    fn the_shops_come_through() {
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
        let message = ToClient::Shops(shops);
        assert_eq!(decode::<ToClient>(&encode(&message)), Some(message));
    }

    #[test]
    fn carless_and_here_come_through() {
        let message = ToClient::Carless {
            garage: 2,
            said: "You have no car".into(),
        };
        assert_eq!(decode::<ToClient>(&encode(&message)), Some(message));
        for message in [
            ToServer::Here,
            ToServer::EnterEvent(2),
            ToServer::LeaveEvent,
        ] {
            assert_eq!(decode::<ToServer>(&encode(&message)), Some(message));
        }
    }

    #[test]
    fn the_events_come_through() {
        let events = crate::events::parse(crate::events::LIST).unwrap();
        let message = ToClient::Events(events.iter().map(crate::events::Event::listed).collect());
        assert_eq!(decode::<ToClient>(&encode(&message)), Some(message));
    }

    /// The first bytes named are the messages' tags.
    #[test]
    fn the_named_first_bytes_are_the_tags() {
        let looks = ToClient::Looks {
            car: 3,
            looks: Box::new(Looks::of(&CarSetup::default())),
        };
        assert_eq!(encode(&looks)[0], ToClient::LOOKS);
        let catalogue = ToClient::Catalogue(crate::catalogue::builtin());
        assert_eq!(encode(&catalogue)[0], ToClient::CATALOGUE);
    }

    #[test]
    fn looks_out_of_the_catalogues_are_refused() {
        let mut looks = Looks::of(&CarSetup::default());
        looks.build.chassis = crate::catalogue::builtin().chassis.len();
        let message = ToClient::Looks {
            car: 3,
            looks: Box::new(looks),
        };
        assert_eq!(decode::<ToClient>(&encode(&message)), None);
    }
}
