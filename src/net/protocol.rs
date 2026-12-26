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
use crate::chassis::{CarBuild, FACTORY_TOE, RollBar};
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
use crate::wheels::{Bolts, Rim, TireSize, Wheel};

/// Changes whenever the messages do: a client and server must agree on it.
pub const PROTOCOL: u32 = 293;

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
    /// What would come of such works on our car, nothing done (a shop's dialog asks before we do):
    /// answered with `Tried`.
    Try { id: u32, works: Vec<Work> },
    /// Find a way for a pipe or a header made of tube in our car, at the shop it's at that makes them:
    /// answered with `Laid`, some seconds later. A newer one takes the place of one waiting.
    Lay {
        id: u32,
        wanted: crate::geometry::exhaust::making::Wanted,
    },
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
    /// A tune of ours saved or deleted (answered with `Tunes`).
    Tune(crate::tunes::TuneAct),
    /// A new tune on our car's programmable ECU from the laptop in it, the car driving on
    /// (answered with `Retuned`).
    LaptopTune(Box<crate::physics::engine::ecu::Ecu>),
    /// Knob `knob` of the part at `at` in our car set to `value` from the driver's seat: the
    /// seat's or a mirror's (see `adjust`; answered with `Adjusted`).
    Adjust {
        at: crate::fitting::Path,
        knob: u8,
        value: f32,
    },
    /// About our ECU logs (see `logs`): answered with `Logging`.
    Log(crate::logs::LogAsk),
    /// The maps of our car's engine built of `parts` (only set otherwise: the dyno's
    /// trial), baked if need be (see `trials`): answered with `BakedFor`.
    BakeFor {
        parts: Box<crate::physics::engine::parts::Parts>,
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
    /// Quick travel: our car flown to the travel point `to` (its place in the list,
    /// `ToClient::Travel`) by rocket. Refused with `TravelRefused`; taken up, the server
    /// has our car (`Yours::taken`) until it's set down there.
    Travel { to: u16 },
    /// We have the map round the travel point our car flies to: the rocket may land
    /// (it holds under its parachute until then, `travel::flight::HOLD`).
    TripReady,
}

/// Server to client.
#[derive(Clone, Debug, PartialEq)]
pub enum ToClient {
    Welcome {
        you: PlayerId,
        /// What we're called here: the name asked for may be another player's already
        /// (`accounts::told_apart`), and an account's is as it was made.
        name: String,
        /// Our car's number (the server sends our own car's state like any other while it
        /// has it, see `Yours::taken`).
        car: CarId,
        /// Whether the server has chat on.
        chat: bool,
    },
    Refused(String),
    /// The server's map, as the answer to a hello on another: its fingerprint (the baked
    /// file's hash, `terrain::fingerprint`) and where its split files are fetched from over
    /// HTTP (the server's `--map-url`: absolute, or a path on the server's host). See
    /// `net::map_stream`.
    MapIs {
        fingerprint: u64,
        url: String,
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
    /// Where cars are and how they move, all as of one time (made by `ToClient::cars`;
    /// sent as `Stamped`), and as of which step of the player's (the latest the server
    /// had driven their car through: what their wakes go by, see `net::drafting`).
    Cars {
        step: u32,
        cars: Vec<(CarId, CarState)>,
    },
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
    /// The weather where the player is (see `crate::weather`): told with the clock.
    Weather(crate::weather::Told),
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
    /// Where quick travel goes (`travel`), told after the events, and the rocket's model
    /// (its fingerprint, `ToServer::Model`).
    Travel {
        points: Vec<crate::travel::TravelPoint>,
        rocket: u64,
    },
    /// Why quick travel (`ToServer::Travel`) was refused.
    TravelRefused(String),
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
    /// The seat or a mirror of our car set (`ToServer::Adjust`), or why not.
    Adjusted {
        at: crate::fitting::Path,
        knob: u8,
        value: f32,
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
    /// Which parts of our car are in each other's way, and which would have been after works just
    /// refused for it (`Work`), as solids to draw: after joining if any are, and whenever that
    /// changes (`geometry::fit`).
    Fit(Box<crate::geometry::Fit>),
    /// Why the works of the trial `id` (`ToServer::Try`) wouldn't be done, if they wouldn't, and what
    /// would be in what's way.
    Tried {
        id: u32,
        why: Option<String>,
        hits: Vec<crate::geometry::Collision>,
    },
    /// The way found for what we asked for (`ToServer::Lay`), or why there's none.
    Laid {
        id: u32,
        plan: Option<crate::geometry::exhaust::making::Plan>,
        why: String,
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
            ToClient::Cars { .. }
                | ToClient::Map(_)
                | ToClient::Pings(_)
                | ToClient::Heli(_)
                | ToClient::Pace { .. }
                | ToClient::Yours(_)
        )
    }

    /// `Cars` messages of `states` (in their order) as of the player's step `step`: a
    /// message for each run of states of one time, each split to fit `CARS_BYTES`.
    pub fn cars(step: u32, states: &[(CarId, CarState)]) -> Vec<ToClient> {
        let mut messages = Vec::new();
        let (mut start, mut bytes) = (0, CARS_HEADER);
        for (i, (_, state)) in states.iter().enumerate() {
            let length = state.wire_len();
            if i > start && (bytes + length > CARS_BYTES || state.time != states[start].1.time) {
                messages.push(ToClient::Cars {
                    step,
                    cars: states[start..i].to_vec(),
                });
                (start, bytes) = (i, CARS_HEADER);
            }
            bytes += length;
        }
        if start < states.len() {
            messages.push(ToClient::Cars {
                step,
                cars: states[start..].to_vec(),
            });
        }
        messages
    }
}

/// The most bytes of a `Cars` message: what a datagram holds (`MAX_DATAGRAM`, 1200, less
/// QUIC's and WebTransport's headers), with a margin; a longer one would go on the stream.
pub const CARS_BYTES: usize = 1100;
/// A `Cars` message's bytes before its states: the tag, the step, the time, how many.
const CARS_HEADER: usize = 1 + 4 + 8 + 1;
/// A state's bytes in a `Cars` message (`CarState::wire_len`): its car's id and the state
/// without a helicopter; one adds `HELI_BYTES`.
const STATE_BYTES: usize = 4 + 12 + 8 + 8 + 8 + 4 * 6 + 10 + 2;
const HELI_BYTES: usize = 12 + 12 + 8 + 4;
const ROCKET_BYTES: usize = 4 + 4;

/// Where a car is and how it moves, at `time` on the server's clock (s). The server keeps
/// it exact; on the wire it's packed (see its encoding), so what a game has of another car
/// is within the resolutions listed there.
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
    /// Nobody drives it, the server moves it (its rescue helicopter or rocket has it): nothing a
    /// game does changes where it goes, so games show it as it went, a little late
    /// (between states), rather than guessing ahead.
    pub scripted: bool,
    /// It leaves a wake for the cars near (see `net::drafting`): not a ghost, and not a
    /// player's car where players don't collide.
    pub wake: bool,
    /// The rescue helicopter that's coming for the car, carrying it or flying off (its
    /// time on the same clock as the state's).
    pub heli: Option<HeliPose>,
    /// The rocket flying it on a quick travel (see `travel::flight`).
    pub rocket: Option<RocketState>,
}

/// A quick travel's rocket as of a car's state: how far on its flight is (the trip's
/// clock, s), the cloud sea's base under it (m: the clouds are drawn for the flight by
/// the traveller's game), whether it holds under its parachute for the map round the
/// point (the clock stands still).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RocketState {
    pub clock: f32,
    pub clouds: f32,
    pub held: bool,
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
    19 => Log(ask),
    20 => BakeFor { parts },
    22 => Dyno(ask),
    23 => PutSpec { spec },
    24 => Follow { player },
    25 => EventAct(act),
    26 => LeaveEvent,
    27 => LaptopTune(ecu),
    32 => Adjust { at, knob, value },
    28 => Travel { to },
    29 => TripReady,
    30 => Try { id, works: crate::fitting::read_works },
    31 => Lay { id, wanted },
});

// (`LOOKS` and `CATALOGUE` are 4 and 18.)
tagged!(ToClient {
    0 => Welcome { you, name, car, chat },
    1 => Refused(why),
    2 => Joined { id, name, ai },
    3 => Left { id },
    4 => Looks { car, looks },
    5 => Cars { step, cars as Stamped },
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
    30 => MapIs { fingerprint, url },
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
    46 => Travel { points, rocket },
    47 => TravelRefused(why),
    48 => Weather(told),
    49 => Fit(fit),
    50 => Tried { id, why, hits },
    51 => Laid { id, plan, why },
    52 => Adjusted { at, knob, value, why },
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

/// A state alone: its time, then as in a `Cars` message (see `CarState::put_packed`).
impl Wire for CarState {
    fn put(&self, out: &mut Vec<u8>) {
        self.time.put(out);
        self.put_packed(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let time = r.get()?;
        CarState::get_packed(r, time)
    }
}

/// A `Cars` message's states: their one time (an `f64`), how many (a byte), then each
/// car's id and state (`CarState::put_packed`). `ToClient::cars` makes the messages so.
pub struct Stamped(pub Vec<(CarId, CarState)>);

impl Wire for Stamped {
    fn put(&self, out: &mut Vec<u8>) {
        let time = self.0.first().map_or(0.0, |(_, state)| state.time);
        debug_assert!(self.0.iter().all(|(_, state)| state.time == time));
        time.put(out);
        u8::try_from(self.0.len())
            .expect("too many states")
            .put(out);
        for (id, state) in &self.0 {
            id.put(out);
            state.put_packed(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let time: f64 = r.get()?;
        let n = r.get::<u8>()?;
        let states = (0..n).map(|_| Some((r.get()?, CarState::get_packed(r, time)?)));
        Some(Self(states.collect::<Option<_>>()?))
    }
}

// The resolutions of a car's state on the wire. Positions stay `f32` (the map is over
// 10 km across). The others are picked well below what's seen or heard, and so that
// another car carried on by our game, which our car's prediction meets (`others_at`,
// `push_off_remote_cars`, the wakes), goes where it went: `predict` takes an acceleration
// from two states a 30th of a second apart, so a velocity's error counts 30 times over
// there. The rotation's resolution is `wire::put_rotation`'s.
/// The velocity's (m/s): 0.25 mm/s at most off, so the acceleration taken from two
/// states a 30th of a second apart is within 0.015 m/s² (0.3 mm carried on 0.2 s, 5 mm
/// over `PREDICT`'s longest 0.8 s; the rotation's error, turning the velocity into the
/// car's frame, adds a tenth of that at 40 m/s); up to 512 m/s.
const VELOCITY_STEP: f32 = 1.0 / 2048.0;
/// The angular velocity's (rad/s): at most 0.12 mrad/s off (0.1 mrad over 0.8 s); up to
/// 256 rad/s.
const ANGULAR_STEP: f32 = 1.0 / 4096.0;
/// A lower arm's angle's (rad): 0.06 mrad at most off, under 0.05 mm at a hub; ±4 rad.
const THETA_STEP: f32 = 1.0 / 8192.0;
/// A wheel's steering angle's (rad): 0.03 mrad, 0.002°, at most off; ±2 rad.
const STEER_STEP: f32 = 1.0 / 16384.0;
/// A wheel's turn's (rad, modulo `looks::SPIN_PERIOD`): 0.35° at most off, 2 mm at a
/// tread.
const SPIN_STEP: f32 = crate::looks::SPIN_PERIOD / 65536.0;
/// The engine's speed's (rpm): 0.25 rpm at most off, a sixtieth of a semitone at idle;
/// up to 32767 rpm.
const RPM_STEP: f32 = 0.5;
/// How full the cylinders get's (up to 4).
const FILL_STEP: f32 = 4.0 / 65535.0;
/// The turbo's speed's (rad/s): 0.5 rad/s at most off; up to 65535 rad/s.
const TURBO_STEP: f32 = 1.0;
/// The air the diverter valves let out's (kg/s, up to 10).
const DIVERTED_STEP: f32 = 1.0 / 4096.0;

// A state's flags (`put_packed`): the lamps' and the horn's bits (`Lamps::bits`, five),
// whether it leaves a wake, a flat tire's (a bit each) from bit 8, then whether it's a ghost, scripted, has a
// helicopter and that helicopter has it hooked.
const LAMP_BITS: u16 = 0b1_1111;
const WAKE_BIT: u16 = 5;
const FLAT_BIT: u16 = 8;
const GHOST_BIT: u16 = 12;
const SCRIPTED_BIT: u16 = 13;
const HELI_BIT: u16 = 14;
const HOOKED_BIT: u16 = 15;
const ROCKET_BIT: u16 = 6;
const HELD_BIT: u16 = 7;

impl CarState {
    /// As a game reads it from a `Cars` message (at the resolutions of `put_packed`): what
    /// the server keeps of what it sent for the wakes (see `net::drafting`); none if the
    /// game couldn't read it either.
    #[cfg(any(test, server))]
    pub fn as_sent(&self) -> Option<Self> {
        let mut bytes = Vec::with_capacity(self.wire_len());
        self.put_packed(&mut bytes);
        Self::get_packed(&mut Reader::new(&bytes), self.time)
    }

    /// Its bytes in a `Cars` message, its car's id's with them.
    pub fn wire_len(&self) -> usize {
        STATE_BYTES
            + if self.heli.is_some() { HELI_BYTES } else { 0 }
            + if self.rocket.is_some() {
                ROCKET_BYTES
            } else {
                0
            }
    }

    /// Without its time (a `Cars` message's, its helicopter's the same): the position
    /// (`f32`s), the rotation (`wire::put_rotation`), the velocity and angular velocity
    /// (`wire::put_vector`), each wheel's arm angle, steering angle (`i16`s) and turn
    /// (a `u16`), the engine's speed, fill, turbo speed and diverted air (`u16`s), its
    /// bits (the dead cylinders', whether it runs, whether its ignition is cut), the
    /// state's flags (a `u16`, see `GHOST_BIT`), then the helicopter if there's one
    /// (position, velocity, rotation, cable) and the rocket if there's one (its clock and
    /// clouds, `f32`s). Each resolution is at its step's constant.
    fn put_packed(&self, out: &mut Vec<u8>) {
        use super::wire::{put_rotation, put_signed, put_unsigned, put_vector};
        self.position.put(out);
        put_rotation(self.rotation, out);
        put_vector(self.velocity, VELOCITY_STEP, out);
        put_vector(self.angular_velocity, ANGULAR_STEP, out);
        let mut flags = u16::from(self.motion.lamps.bits()) & LAMP_BITS;
        for (i, wheel) in self.motion.wheels.iter().enumerate() {
            put_signed(wheel.theta, THETA_STEP, out);
            put_signed(wheel.steer, STEER_STEP, out);
            let turn = (wheel.spin.rem_euclid(crate::looks::SPIN_PERIOD) / SPIN_STEP).round();
            (turn as u32 as u16).put(out);
            flags |= u16::from(wheel.flat) << (FLAT_BIT + i as u16);
        }
        let engine = &self.motion.engine;
        put_unsigned(engine.rpm, RPM_STEP, out);
        put_unsigned(engine.fill, FILL_STEP, out);
        put_unsigned(engine.turbo_speed, TURBO_STEP, out);
        put_unsigned(engine.diverted, DIVERTED_STEP, out);
        let bits = (engine.dead & DEAD_BITS)
            | u16::from(engine.running) << RUNNING_BIT
            | u16::from(engine.cut) << CUT_BIT;
        bits.put(out);
        flags |= u16::from(self.ghost) << GHOST_BIT
            | u16::from(self.scripted) << SCRIPTED_BIT
            | u16::from(self.wake) << WAKE_BIT
            | u16::from(self.heli.is_some()) << HELI_BIT
            | u16::from(self.heli.is_some_and(|heli| heli.hooked)) << HOOKED_BIT
            | u16::from(self.rocket.is_some()) << ROCKET_BIT
            | u16::from(self.rocket.is_some_and(|rocket| rocket.held)) << HELD_BIT;
        flags.put(out);
        if let Some(heli) = &self.heli {
            heli.position.put(out);
            heli.velocity.put(out);
            put_rotation(heli.rotation, out);
            heli.cable.put(out);
        }
        if let Some(rocket) = &self.rocket {
            rocket.clock.put(out);
            rocket.clouds.put(out);
        }
    }

    /// What `put_packed` wrote, at `time` (bits that mean nothing set are malformed).
    fn get_packed(r: &mut Reader, time: f64) -> Option<Self> {
        use super::wire::{get_rotation, get_signed, get_unsigned, get_vector};
        let position = r.get()?;
        let rotation = get_rotation(r)?;
        let velocity = get_vector(r, VELOCITY_STEP)?;
        let angular_velocity = get_vector(r, ANGULAR_STEP)?;
        let mut wheels = [WheelMotion::default(); 4];
        for wheel in &mut wheels {
            wheel.theta = get_signed(r, THETA_STEP)?;
            wheel.steer = get_signed(r, STEER_STEP)?;
            wheel.spin = f32::from(r.get::<u16>()?) * SPIN_STEP;
        }
        let rpm = get_unsigned(r, RPM_STEP)?;
        let fill = get_unsigned(r, FILL_STEP)?.min(4.0);
        let turbo_speed = get_unsigned(r, TURBO_STEP)?;
        let diverted = get_unsigned(r, DIVERTED_STEP)?.min(10.0);
        let bits: u16 = r.get()?;
        (bits & !(DEAD_BITS | 1 << RUNNING_BIT | 1 << CUT_BIT) == 0).then_some(())?;
        let flags: u16 = r.get()?;
        let flag = |bit: u16| flags & 1 << bit != 0;
        for (i, wheel) in wheels.iter_mut().enumerate() {
            wheel.flat = flag(FLAT_BIT + i as u16);
        }
        let heli = match flag(HELI_BIT) {
            true => Some(HeliPose {
                time,
                position: r.get()?,
                velocity: r.get()?,
                rotation: get_rotation(r)?,
                cable: r
                    .get::<f32>()
                    .filter(|cable| (0.0..100.0).contains(cable))?,
                hooked: flag(HOOKED_BIT),
            }),
            false if flag(HOOKED_BIT) => return None,
            false => None,
        };
        let rocket = match flag(ROCKET_BIT) {
            true => Some(RocketState {
                clock: r
                    .get::<f32>()
                    .filter(|clock| (0.0..=crate::travel::flight::TRIP).contains(clock))?,
                clouds: r.get::<f32>().filter(|clouds| clouds.is_finite())?,
                held: flag(HELD_BIT),
            }),
            false if flag(HELD_BIT) => return None,
            false => None,
        };
        Some(Self {
            time,
            position,
            rotation,
            velocity,
            angular_velocity,
            motion: Motion {
                wheels,
                engine: EngineRun {
                    running: bits & 1 << RUNNING_BIT != 0,
                    rpm,
                    fill,
                    turbo_speed,
                    diverted,
                    dead: bits & DEAD_BITS,
                    cut: bits & 1 << CUT_BIT != 0,
                },
                lamps: Lamps::from_bits((flags & LAMP_BITS) as u8),
            },
            ghost: flag(GHOST_BIT),
            scripted: flag(SCRIPTED_BIT),
            wake: flag(WAKE_BIT),
            heli,
            rocket,
        })
    }
}

fields!(HeliPose {
    time,
    position,
    velocity,
    rotation,
    cable,
    hooked,
} check |pose| pose.cable >= 0.0 && pose.cable < 100.0);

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
            bars: r.get()?,
            wheels: r.get()?,
            camber: r.get()?,
            pressure: r.get()?,
            // Not sent: nobody else sees them.
            toe: FACTORY_TOE,
            brake_balance: None,
            perches: [None; 2],
            wing: 0.0,
            rear_bay: r.get()?,
            deadening: r.get::<f32>()?.clamp(0.0, 1.0),
            // Not sent: the geometry others draw has the caster (`AxleLooks`).
            caster: 0.0,
            plates: None,
            dampers: [None; 2],
        };
        let fine = build.chassis < catalogue.chassis.len()
            && build.paint < catalogue.paints.len()
            && build.gearbox < catalogue.gearboxes.len()
            && build.clutch < catalogue.clutches.len()
            && build.rear_bay.is_none_or(|d| {
                (catalogue.defs.get(d)).is_some_and(|def| {
                    matches!(def.does, crate::items::Does::EngineSubframe(_))
                        && crate::items::chassis_for(catalogue, def) == Some(build.chassis)
                })
            })
            && (build.bars.iter()).all(|bar| (0.0..=1e5).contains(&bar.rate))
            && build.wheels.iter().all(|w| {
                w.compound < catalogue.compounds.len()
                    && w.design < catalogue.designs.len()
                    && (10..=24).contains(&w.rim.diameter)
                    && (100..=1000).contains(&w.tire.width)
                    && (20..=90).contains(&w.tire.aspect)
            });
        fine.then_some(build)
    }
}

fields!(Wheel {
    rim,
    design,
    tire,
    compound
});
fields!(Rim {
    diameter,
    width,
    et,
    bolts,
    bore
});
fields!(Bolts { studs, circle });
fields!(RollBar {
    diameter,
    rate,
    run
});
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
        self.leaves.put(out);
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
            leaves: r
                .get::<Vec3>()?
                .clamp(Vec3::splat(-10.0), Vec3::splat(10.0)),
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
    use crate::maths;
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
            // Nor the coilovers' perches (the formula car's).
            looks.build.perches = [None; 2];
            // Nor the brakes' balance (the formula car has a balance bar).
            looks.build.brake_balance = None;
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

    /// Numbers that look random, the same every run.
    struct Lcg(u64);

    impl Lcg {
        /// In 0..1.
        fn unit(&mut self) -> f32 {
            self.0 = (self.0.wrapping_mul(6364136223846793005)).wrapping_add(1442695040888963407);
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
    }

    /// A state as a car might be in: every field away from round numbers.
    fn odd_state(n: u32) -> CarState {
        let mut random = Lcg(u64::from(n) + 1);
        let mut x = |range: f32| (random.unit() * 2.0 - 1.0) * range;
        let wheel = |x: &mut dyn FnMut(f32) -> f32| WheelMotion {
            theta: x(0.4),
            steer: x(0.6),
            spin: x(1e5),
            flat: x(1.0) > 0.5,
        };
        let wheels = [(); 4].map(|_| wheel(&mut x));
        CarState {
            time: 1234.567 + f64::from(n),
            position: Vec3::new(x(6000.0), x(300.0), x(6000.0)),
            rotation: Quat::from_euler(EulerRot::YXZ, x(3.1), x(1.5), x(3.1)),
            velocity: Vec3::new(x(80.0), x(20.0), x(80.0)),
            angular_velocity: Vec3::new(x(3.0), x(5.0), x(3.0)),
            motion: Motion {
                wheels,
                engine: EngineRun {
                    running: x(1.0) > 0.0,
                    rpm: 4000.0 + x(3000.0),
                    fill: 1.5 + x(1.5),
                    turbo_speed: 9000.0 + x(9000.0),
                    diverted: 0.2 + x(0.2),
                    dead: 0b1010,
                    cut: x(1.0) > 0.0,
                },
                lamps: Lamps::from_bits((x(16.0) + 16.0) as u8),
            },
            ghost: x(1.0) > 0.0,
            scripted: x(1.0) > 0.0,
            wake: !n.is_multiple_of(3),
            heli: n.is_multiple_of(3).then(|| HeliPose {
                time: 1234.567 + f64::from(n),
                position: Vec3::new(x(6000.0), 50.0 + x(30.0), x(6000.0)),
                velocity: Vec3::new(x(30.0), x(5.0), x(30.0)),
                rotation: Quat::from_rotation_y(x(3.1)),
                cable: 10.0 + x(5.0),
                hooked: x(1.0) > 0.0,
            }),
            rocket: (n % 4 == 1).then(|| RocketState {
                clock: (x(15.0) + 15.0) / 2.0,
                clouds: 300.0 + x(200.0),
                held: x(1.0) > 0.0,
            }),
        }
    }

    /// `read` is `sent` as near as its encoding has it.
    fn as_sent(sent: &CarState, read: &CarState) {
        let near = |a: f32, b: f32, step: f32, what: &str| {
            assert!((a - b).abs() <= step * 0.5001, "{what}: {a} sent, {b} read");
        };
        assert_eq!(read.time, sent.time);
        assert_eq!(read.position, sent.position);
        // (The angle between the two rotations: glam's `angle_between` is coarser.)
        let turned = |a: Quat, b: Quat| {
            let d = (a - b).length().min((a + b).length());
            4.0 * maths::asin(d / 2.0)
        };
        let off = turned(sent.rotation, read.rotation);
        assert!(off < 5e-6, "turned {off} rad");
        for i in 0..3 {
            near(
                sent.velocity[i],
                read.velocity[i],
                VELOCITY_STEP,
                "velocity",
            );
            near(
                sent.angular_velocity[i],
                read.angular_velocity[i],
                ANGULAR_STEP,
                "turning",
            );
        }
        for (a, b) in sent.motion.wheels.iter().zip(&read.motion.wheels) {
            near(a.theta, b.theta, THETA_STEP, "theta");
            near(a.steer, b.steer, STEER_STEP, "steer");
            let off = WheelMotion::turned(a.spin, b.spin);
            // (The sent spin's own f32 is coarse that far out.)
            near(
                off,
                0.0,
                SPIN_STEP + 4.0 * a.spin.abs() * f32::EPSILON,
                "spin",
            );
            assert_eq!(a.flat, b.flat);
        }
        let (a, b) = (&sent.motion.engine, &read.motion.engine);
        near(a.rpm, b.rpm, RPM_STEP, "rpm");
        near(a.fill, b.fill, FILL_STEP, "fill");
        near(a.turbo_speed, b.turbo_speed, TURBO_STEP, "turbo");
        near(a.diverted, b.diverted, DIVERTED_STEP, "diverted");
        assert_eq!((a.running, a.dead, a.cut), (b.running, b.dead, b.cut));
        assert_eq!(sent.motion.lamps, read.motion.lamps);
        assert_eq!(
            (sent.ghost, sent.scripted, sent.wake),
            (read.ghost, read.scripted, read.wake)
        );
        assert_eq!(sent.heli.is_some(), read.heli.is_some());
        if let (Some(a), Some(b)) = (sent.heli, read.heli) {
            assert_eq!(
                (a.position, a.velocity, a.cable),
                (b.position, b.velocity, b.cable)
            );
            assert_eq!((a.time, a.hooked), (b.time, b.hooked));
            assert!(turned(a.rotation, b.rotation) < 5e-6);
        }
        assert_eq!(sent.rocket, read.rocket);
    }

    #[test]
    fn a_state_is_small_and_read_within_its_resolutions() {
        for n in 0..200 {
            let state = odd_state(n);
            let message = ToClient::Cars {
                step: n,
                cars: vec![(7, state)],
            };
            let bytes = encode(&message);
            assert_eq!(bytes.len(), CARS_HEADER + state.wire_len());
            let Some(ToClient::Cars { step, cars: read }) = decode::<ToClient>(&bytes) else {
                panic!("didn't read back");
            };
            assert_eq!((step, read[0].0), (n, 7));
            as_sent(&state, &read[0].1);
            // As the server keeps it, the same.
            assert_eq!(state.as_sent(), Some(read[0].1));
            // Read and written again, the same bytes.
            assert_eq!(encode(&ToClient::Cars { step, cars: read }), bytes);
        }
        assert_eq!(STATE_BYTES, 76);
        assert_eq!(HELI_BYTES, 36);
        let message = ToClient::Heli(odd_state(0).heli.unwrap());
        assert_eq!(decode::<ToClient>(&encode(&message)), Some(message));
    }

    #[test]
    fn a_stopped_car_reads_back_stopped() {
        let state = CarState {
            time: 12.5,
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            motion: Motion::default(),
            ghost: false,
            scripted: false,
            wake: true,
            heli: None,
            rocket: None,
        };
        assert_eq!(decode::<CarState>(&encode(&state)), Some(state));
    }

    #[test]
    fn the_cars_messages_fit_a_datagram_and_keep_their_order() {
        let mut states: Vec<(CarId, CarState)> = (0..40).map(|n| (n, odd_state(n))).collect();
        // Two times: the first 30 of one, the rest of another.
        let time = states[0].1.time;
        for (n, (_, state)) in states.iter_mut().enumerate() {
            state.time = if n < 30 { time } else { time + 1.0 };
            if let Some(heli) = &mut state.heli {
                heli.time = state.time;
            }
        }
        let messages = ToClient::cars(9, &states);
        let mut read = Vec::new();
        for message in &messages {
            let bytes = encode(message);
            assert!(bytes.len() <= CARS_BYTES, "{} bytes", bytes.len());
            let Some(ToClient::Cars { step: 9, cars }) = decode::<ToClient>(&bytes) else {
                panic!("didn't read back");
            };
            assert!(cars.iter().all(|(_, state)| state.time == cars[0].1.time));
            read.extend(cars);
        }
        assert_eq!(read.len(), states.len());
        for ((id, sent), (read_id, read)) in states.iter().zip(&read) {
            assert_eq!(id, read_id);
            as_sent(sent, read);
        }
        assert!(ToClient::cars(9, &[]).is_empty());
    }

    /// A `Cars` message cut short or with bytes changed is refused or read as some state,
    /// never a panic, and nothing read is out of what a state can be.
    #[test]
    fn a_damaged_cars_message_never_panics() {
        let states: Vec<(CarId, CarState)> = (0..6).map(|n| (n, odd_state(n))).collect();
        let mut states = states;
        for (_, state) in &mut states {
            state.time = 5.0;
            if let Some(heli) = &mut state.heli {
                heli.time = 5.0;
            }
        }
        let bytes = encode(&ToClient::Cars {
            step: 9,
            cars: states,
        });
        for end in 0..bytes.len() {
            assert_eq!(decode::<ToClient>(&bytes[..end]), None, "cut at {end}");
        }
        let mut random = Lcg(9);
        let mut read = 0;
        for _ in 0..20_000 {
            let mut damaged = bytes.clone();
            for _ in 0..1 + (random.unit() * 4.0) as usize {
                let at = (random.unit() * damaged.len() as f32) as usize % damaged.len();
                damaged[at] = (random.unit() * 256.0) as u8;
            }
            let Some(ToClient::Cars { cars, .. }) = decode::<ToClient>(&damaged) else {
                continue;
            };
            read += 1;
            for (_, state) in cars {
                assert!(state.time.is_finite() && state.position.is_finite());
                assert!(state.rotation.is_normalized(), "{}", state.rotation);
                assert!(state.velocity.is_finite() && state.angular_velocity.is_finite());
                let engine = state.motion.engine;
                assert!((0.0..=4.0).contains(&engine.fill), "{}", engine.fill);
                assert!((0.0..=10.0).contains(&engine.diverted));
                if let Some(heli) = state.heli {
                    assert!(heli.rotation.is_normalized() && heli.position.is_finite());
                }
            }
        }
        assert!(read > 0, "some damage reads as a state");
    }

    /// What other cars' states cost a player and the server (`-- --ignored --nocapture`),
    /// and how big our own car's state (`Yours`) is: over `MAX_DATAGRAM` (1200), it goes
    /// on the stream.
    #[test]
    #[ignore]
    fn what_the_states_cost() {
        let terrain = crate::terrain::Terrain::flat();
        let car = crate::car::Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        let state = CarState {
            time: 1234.5,
            position: car.body.position,
            rotation: car.body.rotation,
            velocity: car.body.velocity,
            angular_velocity: car.body.angular_velocity,
            motion: Motion::of(&car),
            ghost: false,
            scripted: false,
            wake: true,
            heli: None,
            rocket: None,
        };
        let cars = |cars| encode(&ToClient::Cars { step: 0, cars }).len();
        let header = cars(vec![]);
        let one = cars(vec![(7, state)]) - header;
        let states: Vec<_> = (0..16).map(|i| (1000 + i, state)).collect();
        let messages: Vec<usize> = (ToClient::cars(0, &states).iter())
            .map(|message| encode(message).len())
            .collect();
        let total: usize = messages.iter().sum();
        let rate = super::super::RATES[0].1 as usize;
        println!(
            "a car {one} B ({header} B a message); 16 cars {messages:?} = {total} B; \
             {} B/s to a player with 16 near; 10 such players {} B/s",
            total * rate,
            total * rate * 10
        );
        let mut most = 0;
        for (chassis, model) in crate::catalogue::builtin().chassis.iter().enumerate() {
            for option in 0..model.engines.len() {
                let setup = CarSetup::factory(chassis, option);
                let car = crate::car::Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
                let yours = ToClient::Yours(Yours {
                    step: 1,
                    time: 2.0,
                    moved: 1,
                    taken: None,
                    state: crate::snapshot::save(&car),
                });
                most = most.max(encode(&yours).len());
            }
        }
        println!("Yours: up to {most} B");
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
        let shops = crate::shops::listed();
        let message = ToClient::Shops(shops);
        let catalogue = crate::catalogue::builtin();
        let read = crate::net::wire::decode_with::<ToClient>(&encode(&message), Some(&catalogue));
        assert_eq!(read, Some(message));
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
