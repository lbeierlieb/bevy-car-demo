//! The server's side: players join, and every car's state goes to the players near it (the
//! nearer, the more often), its looks before that and after every change, and the name
//! it shows (players' cars their player's, traffic none). The traffic's cars and the
//! players' are sent alike, numbered by one counter (`traffic::CarNumbers`). A player
//! who falls silent is frozen for the others (and traffic stops coming for them), and
//! dropped after a while. Each player is an entity with a `Peer`, and a `traffic::Anchor`
//! and `traffic::Visitor` while their car is heard from, so traffic drives around them,
//! keeps its distance and crashes into them (not while their car is a ghost, at a shop).
//! Once a second each player is told where the others
//! are for the map: nobody, the ones near them or everyone, as the server is set
//! (`MapPlayers`), and every two seconds everyone's ping (the connection's round trip).
//! Every state goes out stamped on the server's clock, so a player has one clock for every
//! car they're sent.
//! With chat on, what a player writes goes to everyone in their realm (cleaned up, a few
//! lines at a time at most), and everyone is told in the chat who joined and left.
//! A player's entity may have a `Realm` (an event's round): they then see only the cars
//! in it (players' and its traffic's), and only they see theirs.
//! A race's AI drivers are players too (`Peer::bot`), with no connection
//! (`link::Nowhere`): their cars are driven, collided, judged and sent like anyone's, but
//! they're never timed out, saved, told anything or listed, and never host.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use super::accounts::{AccountId, Accounts, Admitted, clean_name, told_apart};
use super::bakes::BakedMaps;
use super::daytime::{Daytime, GameClock, TELL_EVERY};
use super::link::{Link, Listener};
use super::protocol::{
    CarId, CarState, MapPlayer, NameTag, PROTOCOL, PlayerId, SERVER, ToClient, ToServer, clean_chat,
};
use super::shadow::{Shadow, Spot, Tick};
use super::spots::join_spot;
use super::wire::{decode_with, encode};
use super::{NEAR, RATES, SEND_RATE, now};
use crate::car::{CarSetup, ResetRule};
use crate::catalogue::{Catalogue, Current};
use crate::events::Event;
use crate::events::ai::chase::Seen;
use crate::events::ai::traffic::{self as by_road, Vehicle};
use crate::events::ai::{Other, SEE, Sense};
use crate::events::rounds::{EventAction, EventMenuAct, Lines, Rounds, build_lines, run_rounds};
use crate::events::view::Rgba;
use crate::looks::{Looks, Motion, Rig};
use crate::owned::Owned;
use crate::physics::collision::Obb;
use crate::physics::engine::maps::EngineMaps;
use crate::physics::engine::store;
use crate::physics::rigid_body::RigidBody;
use crate::shops::{Shop, ShopKind};
use crate::spec::CarSpec;
use crate::terrain::{Spawn, Terrain};
use crate::traffic::network::Network;
use crate::traffic::{Anchor, CarNumbers, Realm, Traffic, TrafficCar, Visitor};
use crate::travel::TravelPoint;
use crate::weather::Climate;

/// A player not heard from for this long is frozen for the others (s). One whose link is
/// still open is kept that long (a game stops its frames while its window is hidden, its
/// tab in the background or the screen locked, but its connection's keep-alives go on); a
/// link that closes (the game gone, the network lost: the connection's idle timeout) is
/// dropped at once.
const FROZEN: f64 = 1.0;
const TIMEOUT: f64 = 3600.0;
/// The grid players are sorted into for finding who's near whom (m).
const CELL: f32 = 128.0;
const MAP_PER_MESSAGE: usize = 32;
/// How often the other players' places on the map are sent (per second).
const MAP_RATE: f64 = 1.0;
/// The most chat lines a player may write within `CHAT_WINDOW` seconds.
const CHAT_LINES: usize = 5;
const CHAT_WINDOW: f64 = 10.0;
/// How often the cars of players with an account are saved (s; and when they leave).
pub(super) const SAVE_EVERY: f64 = 60.0;
/// How often everyone's ping is sent (per second).
const PING_RATE: f64 = 0.5;
/// How near other players are shown on the map by default (m).
pub const MAP_NEAR: f32 = 200.0;
/// The most AI drivers racing at once by default, in all rounds (`--ai-cars`): about half
/// the server's thread (a car's step is ~2 % of a core at 120 steps a second).
pub const AI_CARS: usize = 24;
/// Why a player on another map is refused by a server without a map URL (`with_map_url`):
/// the game has no map of its own, it streams the server's.
pub const NO_MAP_URL: &str =
    "The server is on another map, and this server has no map URL to fetch it from";
/// How often the server's steps' cost is logged (s).
const LOAD_REPORT: f64 = 10.0;

/// Which other players a player sees on their map (their own car is always there).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MapPlayers {
    Nobody,
    /// The ones within this distance (m).
    Near(f32),
    Everyone,
}

pub struct ServerPlugin;

impl Plugin for ServerPlugin {
    fn build(&self, app: &mut App) {
        // The repo's catalogue in the tests (the server's own is in before: `server_app`).
        #[cfg(test)]
        if !app.world().contains_resource::<Current>() {
            app.insert_resource(Current(crate::catalogue::builtin()));
        }
        // What players ask for, packed for them once and away from the server's thread.
        #[cfg(not(target_arch = "wasm32"))]
        crate::catalogue::models::pack_ahead();
        #[cfg(not(target_arch = "wasm32"))]
        store::pack_ahead();
        app.add_message::<Presence>()
            .add_message::<EventAction>()
            .add_message::<EventMenuAct>()
            .init_resource::<CarNumbers>()
            .init_resource::<Rounds>()
            .init_resource::<Lines>()
            .init_resource::<Traffic>()
            .init_resource::<BakedMaps>()
            .init_resource::<super::laying::Laying>()
            .init_resource::<Tick>()
            .init_resource::<Daytime>()
            .init_resource::<crate::weather::Realms>()
            .init_resource::<Contacts>()
            .init_resource::<Load>()
            .init_resource::<FrameWatch>()
            .insert_resource(Time::<Fixed>::from_hz(crate::sim::CHASSIS_HZ))
            .add_systems(PreUpdate, intake.run_if(resource_exists::<Server>))
            .add_systems(First, frame_starts.run_if(resource_exists::<Server>))
            .add_systems(Last, frame_ends.run_if(resource_exists::<Server>))
            .add_systems(
                Update,
                (
                    keep_time,
                    accept,
                    receive,
                    keep,
                    market,
                    super::logging::answers,
                    run_shadows,
                    (super::trials::run, super::laying::run).chain(),
                    build_lines,
                    run_rounds,
                    list_bots,
                    super::follow::run,
                    super::travel::run,
                    haunt,
                    send,
                )
                    .chain()
                    .run_if(resource_exists::<Server>),
            )
            .add_systems(
                FixedUpdate,
                (think, step_shadows)
                    .chain()
                    .before(crate::sim::simulate)
                    .run_if(resource_exists::<Server>),
            );
    }
}

/// A player joined or left (for telling the server's owner, e.g. `bin/server.rs`'s
/// Telegram bot).
#[derive(Message, Clone, Debug)]
pub struct Presence {
    pub name: String,
    /// Joined, else left.
    pub joined: bool,
    /// How many players there are now.
    pub players: usize,
}

/// The server: where players come from.
#[derive(Resource)]
pub struct Server {
    listener: Box<dyn Listener>,
    /// The next player's number (players' and AI drivers').
    next_id: std::sync::atomic::AtomicU32,
    /// The most players at once.
    max_players: usize,
    /// Who's shown on the players' maps.
    pub(super) map: MapPlayers,
    /// Whether players can chat.
    chat: bool,
    /// Whether players' cars show their names.
    name_tags: bool,
    /// The shops on the map, told to every player who joins.
    shops: Vec<Shop>,
    /// The events on the map, likewise, and how many times they were put there anew
    /// since (what the AI's racing lines were built for, see `events::rounds::Lines`).
    events: Vec<Event>,
    events_version: u32,
    /// Where quick travel goes, told to every player who joins.
    travel: Vec<TravelPoint>,
    /// Where players start.
    spawn: Spawn,
    /// Who's let in and what's kept for them (none: everyone by their name, nothing
    /// kept).
    pub(super) accounts: Option<Accounts>,
    /// When the players' cars were last saved, and their accounts' locks refreshed (s).
    saved: f64,
    refreshed: f64,
    /// What the used parts shops have.
    stocks: super::trading::Stocks,
    /// How many times the server had changed each wallet when the database was last asked
    /// for them (with the locks' refresh): its answer counts only if that's still so.
    asked_money: HashMap<AccountId, u32>,
    /// When states, and the map's players, were last sent (s).
    pub(super) sent: f64,
    map_sent: f64,
    pings_sent: f64,
    /// Whether a player's game may put its car anywhere (`ToServer::Put`), build it of
    /// anything (`ToServer::PutSpec`) and buy cars away from a car dealer: for the
    /// screenshots (`CAR_SIM_TRUST_PLACEMENTS=1` where the server is made, which
    /// `tools/dev/shot.sh` sets) and tests.
    pub trust_placements: bool,
    /// How fast a quick travel's rocket flies (its clock against real time): 1, but slower
    /// for the screenshots (`CAR_SIM_TRIP_PACE`, which `tools/dev/shot.sh` passes on), so
    /// lavapipe's slow frames catch its phases.
    pub trip_pace: f32,
    /// The most AI drivers racing at once, in all rounds (0: none).
    ai_cars: usize,
    /// Where the map's split files are fetched from over HTTP (`--map-url`; told in
    /// `MapIs`, see `net::map_stream`; none: a player on another map is refused).
    map_url: Option<String>,
    /// The game clock (`daytime`).
    clock: GameClock,
    /// The world's weather (`crate::weather`; `--weather`).
    weather: crate::weather::Timeline,
}

/// Another number each time (what the standard library's hash maps are seeded with).
fn random_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let state = std::collections::hash_map::RandomState::new();
    state.build_hasher().finish()
}

impl Server {
    pub fn new(listener: impl Listener) -> Self {
        Self {
            listener: Box::new(listener),
            next_id: 1.into(),
            max_players: 32,
            map: MapPlayers::Near(MAP_NEAR),
            chat: true,
            name_tags: true,
            shops: Vec::new(),
            events: Vec::new(),
            events_version: 0,
            travel: Vec::new(),
            spawn: Spawn::DEFAULT,
            trust_placements: std::env::var("CAR_SIM_TRUST_PLACEMENTS").is_ok(),
            trip_pace: (std::env::var("CAR_SIM_TRIP_PACE").ok())
                .and_then(|pace| pace.parse::<f32>().ok())
                .filter(|pace| (0.01..=1.0).contains(pace))
                .unwrap_or(1.0),
            accounts: None,
            saved: 0.0,
            refreshed: 0.0,
            asked_money: HashMap::new(),
            stocks: super::trading::Stocks::new(random_seed()),
            sent: 0.0,
            map_sent: f64::NEG_INFINITY,
            pings_sent: f64::NEG_INFINITY,
            ai_cars: AI_CARS,
            map_url: None,
            clock: GameClock::default(),
            weather: Self::first_weather(),
        }
    }

    /// The weather a server starts with: in the tests clear, held (a test wanting another
    /// says so, `with_weather`), so no test's cars meet rain by the roll of a seed.
    #[cfg(test)]
    fn first_weather() -> crate::weather::Timeline {
        crate::weather::Timeline {
            seed: 0,
            source: crate::weather::Source::Fixed(crate::weather::Kind::Clear),
        }
    }

    /// The weather a server starts with: a new one every start (as the clock starts its
    /// day again).
    #[cfg(not(test))]
    fn first_weather() -> crate::weather::Timeline {
        crate::weather::Timeline::world(random_seed())
    }

    /// Tells players on another map to fetch its split files (`Terrain::split`) from
    /// `url` over HTTP (absolute, or a path on the server's host).
    pub fn with_map_url(self, url: impl Into<String>) -> Self {
        let url: String = url.into();
        Self {
            map_url: (!url.trim().is_empty()).then(|| url.trim().to_string()),
            ..self
        }
    }

    /// Keeps the time of day by `clock` (on the server's elapsed time; see `daytime`).
    pub fn with_clock(self, clock: GameClock) -> Self {
        Self { clock, ..self }
    }

    /// The world's weather from `source` (the seed's timeline, or a state held).
    pub fn with_weather(self, source: crate::weather::Source) -> Self {
        let weather = crate::weather::Timeline {
            source,
            ..self.weather
        };
        Self { weather, ..self }
    }

    /// The world's weather from `seed` (tests, so it's known).
    #[cfg(test)]
    pub fn with_weather_seed(self, seed: u64) -> Self {
        let weather = crate::weather::Timeline {
            seed,
            ..self.weather
        };
        Self { weather, ..self }
    }

    /// What its used dealers have made up from `seed` (tests, so it's known).
    #[cfg(test)]
    pub fn with_stock_seed(self, seed: u64) -> Self {
        let stocks = super::trading::Stocks::new(seed);
        Self { stocks, ..self }
    }

    /// The world's weather.
    pub fn weather(&self) -> crate::weather::Timeline {
        self.weather
    }

    /// At most `ai_cars` AI drivers racing at once, in all rounds (0: none).
    pub fn with_ai_cars(self, ai_cars: usize) -> Self {
        Self { ai_cars, ..self }
    }

    /// The most AI drivers racing at once.
    pub(crate) fn ai_cars(&self) -> usize {
        self.ai_cars
    }

    /// A new player's number (the AI drivers' too).
    pub(crate) fn next_player(&self) -> PlayerId {
        (self.next_id).fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// Lets players in by their accounts (and guests, as `accounts` says), and keeps their
    /// cars.
    pub fn with_accounts(self, accounts: Accounts) -> Self {
        Self {
            accounts: Some(accounts),
            ..self
        }
    }

    pub fn with_map(self, map: MapPlayers) -> Self {
        Self { map, ..self }
    }

    pub fn with_chat(self, chat: bool) -> Self {
        Self { chat, ..self }
    }

    pub fn with_shops(self, shops: Vec<Shop>) -> Self {
        Self { shops, ..self }
    }

    pub fn with_events(self, events: Vec<Event>) -> Self {
        Self { events, ..self }
    }

    pub fn with_travel(self, travel: Vec<TravelPoint>) -> Self {
        Self { travel, ..self }
    }

    /// Where quick travel goes.
    pub fn travel(&self) -> &[TravelPoint] {
        &self.travel
    }

    pub fn with_spawn(self, spawn: Spawn) -> Self {
        Self { spawn, ..self }
    }

    /// Puts other events on the map (for players joining from now on).
    #[cfg(test)]
    pub fn set_events(&mut self, events: Vec<Event>) {
        self.events = events;
        self.events_version += 1;
    }

    /// The shops on the map.
    pub fn shops(&self) -> &[Shop] {
        &self.shops
    }

    /// The events on the map.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Every shop's and event's marker, and the shop's place in the list if it's a
    /// shop's (where `haunt` makes a car stopped on one a ghost).
    pub fn markers(&self) -> Vec<Marker> {
        let shops = (self.shops.iter().enumerate()).map(|(i, shop)| (shop.at, Some(i)));
        let events = self.events.iter().map(|event| (event.at, None));
        shops.chain(events).collect()
    }

    /// Where the markers are (`markers`), to put cars clear of them.
    pub fn marker_points(&self) -> Vec<Vec2> {
        self.markers().into_iter().map(|(at, _)| at).collect()
    }

    /// How many times the events were put on the map anew (`set_events`).
    pub fn events_version(&self) -> u32 {
        self.events_version
    }

    /// The garage park nearest `p` (map x, z): its place in the shops and its marker's
    /// spot.
    pub(crate) fn garage_near(&self, p: Vec2) -> Option<(u16, Vec2, f32)> {
        let (i, shop) = (self.shops.iter().enumerate())
            .filter(|(_, shop)| shop.kind == ShopKind::Garage)
            .min_by(|(_, a), (_, b)| a.at.distance(p).total_cmp(&b.at.distance(p)))?;
        Some((i as u16, shop.at, shop.yaw()))
    }

    pub fn with_name_tags(self, name_tags: bool) -> Self {
        Self { name_tags, ..self }
    }

    pub fn with_max_players(self, max_players: usize) -> Self {
        Self {
            max_players,
            ..self
        }
    }
}

/// A player connected to the server.
#[derive(Component)]
pub struct Peer {
    pub id: PlayerId,
    /// Their car's number (from `CarNumbers`, like the traffic's).
    pub car: CarId,
    link: Box<dyn Link>,
    /// Their name, once they're let in.
    pub name: Option<String>,
    /// Their account (none: a guest, or a server without accounts), and whether they said
    /// hello and wait to be let in.
    pub account: Option<AccountId>,
    logging_in: bool,
    /// When they were last heard from (s).
    heard: f64,
    /// What they sent since the last frame besides their inputs (`intake` takes those),
    /// for `receive` (none: something that couldn't be read).
    inbox: VecDeque<Option<ToServer>>,
    /// When they last tuned their car from its laptop (s; `stash::laptop_tune`).
    pub retuned: f64,
    /// Their car's latest state as the server drives it (`step_shadows`), and its looks
    /// (with a revision counting the changes), and what it was built of when the looks
    /// were worked out.
    pub state: Option<CarState>,
    pub looks: Option<Arc<Looks>>,
    looks_of: Option<CarSpec>,
    /// How their car's parts fit it, as last worked out and told (`stash::Fitting`).
    pub(super) fitting: super::stash::Fitting,
    revision: u32,
    /// What they've been told of each car near them, and of their own car's tint.
    told: HashMap<CarId, Told>,
    tint_told: Option<Rgba>,
    /// When they wrote their latest chat lines (s), the last `CHAT_LINES`.
    chatted: VecDeque<f64>,
    /// Their car as the server drives it from their inputs.
    pub shadow: Shadow,
    /// Whether their car is a ghost (see `haunt`), and the marker it stopped at (and the
    /// shop's place in the list, if it's a shop's), while it's still near.
    pub ghost: bool,
    at_marker: Option<Marker>,
    /// The garage park they're at without a car (its place in the shops, and its marker's
    /// spot: where a car they drive out in is put).
    pub home: Option<(u16, Vec2, f32)>,
    /// What they own besides the car they drive, and its revision last saved.
    pub owned: Owned,
    pub(super) owned_saved: u32,
    /// What's in their wallet (cents), and how many times the server changed it (a
    /// database's word on it from before a change is stale).
    pub money: i64,
    money_changes: u32,
    /// What they owe for fuel short of a cent (cents).
    fuel_owed: f32,
    /// Their saved tunes, by name.
    tunes: std::collections::BTreeMap<String, String>,
    /// How many things they asked of the marketplace the database hasn't answered yet
    /// (what it did is in the database, not here, until it has), and what they offered
    /// meanwhile (in case it's refused).
    pub(super) market_waiting: u32,
    pub(super) offering: VecDeque<super::trading::Pending>,
    /// What an offer at the marketplace that they're buying (or taking back, for nothing)
    /// costs, until the database has answered: one at a time, its money and its place in the
    /// garage set aside.
    pub(super) buying: Option<i64>,
    /// An AI driver's brain (the player is one): no connection, nothing saved or told.
    pub bot: Option<crate::events::ai::Bot>,
    /// Their car's clock down a drag strip, while they're in a drag race under way
    /// (`events::rounds` sets it, `step_shadows` steps it).
    pub timed: Option<crate::events::drag::Timed>,
    /// When they were last told the game clock (s; `daytime::TELL_EVERY`).
    clock_told: f64,
    /// The weather of the world they see they were last told (`ToClient::Weather`'s
    /// `here`): told again at once when it changes (into or out of an event's round).
    weather_told: Option<crate::weather::Source>,
    /// Their ECU logs: recording, and the one not saved yet.
    pub(super) logging: super::logging::Logging,
    /// The dyno's trial build whose maps they wait for (see `trials`).
    pub(super) trial: Option<super::trials::Wish>,
    /// The player they asked to watch (`ToServer::Follow`; inner none: nobody), until
    /// `follow::run` has looked at it; and whom they watch.
    pub(super) follow_asked: Option<Option<PlayerId>>,
    pub following: Option<(PlayerId, CarId)>,
    /// The travel point they asked to be flown to (`ToServer::Travel`), until
    /// `travel::run` has looked at it.
    pub(super) travel_asked: Option<u16>,
    /// The cars' states sent them lately, as their game reads them: the wakes their car
    /// meets (see `drafting`).
    pub(super) wakes: super::drafting::Wakes,
}

/// What a player has been told of a car: its looks' revision, the name it shows and its
/// tint, and when its next state is due (s).
struct Told {
    revision: u32,
    tag: Option<NameTag>,
    tint: Option<Rgba>,
    due: f64,
}

impl Peer {
    /// Somebody just come over `link` (player `id`, car `car`), last heard from at `heard`:
    /// nobody yet, without a car.
    fn new(id: PlayerId, car: CarId, link: Box<dyn Link>, heard: f64) -> Self {
        Self {
            id,
            car,
            link,
            name: None,
            account: None,
            logging_in: false,
            heard,
            inbox: VecDeque::new(),
            retuned: f64::NEG_INFINITY,
            state: None,
            looks: None,
            looks_of: None,
            fitting: Default::default(),
            revision: 0,
            told: HashMap::new(),
            tint_told: None,
            chatted: VecDeque::new(),
            shadow: Shadow::default(),
            ghost: false,
            at_marker: None,
            home: None,
            owned: Owned::default(),
            owned_saved: 0,
            money: 0,
            money_changes: 0,
            fuel_owed: 0.0,
            tunes: Default::default(),
            market_waiting: 0,
            buying: None,
            offering: VecDeque::new(),
            clock_told: f64::NEG_INFINITY,
            weather_told: None,
            logging: Default::default(),
            trial: None,
            follow_asked: None,
            following: None,
            travel_asked: None,
            wakes: Default::default(),
            bot: None,
            timed: None,
        }
    }

    /// An AI driver called `name` (player `id`, car `car`), its car `shadow` (`direct`,
    /// built): there from now on, never timed out, until the round's over.
    pub(crate) fn bot(
        id: PlayerId,
        car: CarId,
        name: String,
        shadow: Shadow,
        bot: crate::events::ai::Bot,
    ) -> Self {
        // (Always heard from: never frozen or dropped.)
        let heard = f64::INFINITY;
        Self {
            name: Some(name),
            shadow,
            bot: Some(bot),
            ..Self::new(id, car, Box::new(super::link::Nowhere), heard)
        }
    }

    pub(crate) fn tell(&mut self, message: &ToClient) {
        // (An AI driver hears nothing.)
        if self.bot.is_none() {
            self.link.send(message.reliable(), encode(message));
        }
    }

    /// The shop (its place in the server's list) whose marker their car stopped at, while
    /// it's still near.
    pub fn at_shop(&self) -> Option<usize> {
        self.at_marker.and_then(|(_, shop)| shop)
    }

    /// Who the engine maps baked for them are counted for (`BakedMaps::too_many`).
    pub(super) fn counted(&self) -> Option<String> {
        let named = || self.name.as_ref().map(|name| format!("name {name}"));
        (self.account.map(|account| format!("account {account:?}"))).or_else(named)
    }

    /// Adds `delta` cents to their wallet (taking: the server has checked there's enough),
    /// and with an account saves it with everything they own now, in one go: what changed
    /// with it is what the money paid for.
    pub(super) fn pay(&mut self, delta: i64, accounts: Option<&Accounts>, catalogue: &Catalogue) {
        self.paid(delta);
        if let (Some(accounts), Some(account)) = (accounts, self.account) {
            let belongings = super::stash::belongings(self, catalogue);
            accounts.pay(account, delta, Some(belongings));
            self.owned_saved = self.owned.revision;
        }
    }

    /// Pumps `litres` of `sold` into their car, as far as they can pay for it and the tank takes it, and
    /// takes the money. (Fractions of a cent wait for the next litres: nobody pumps for free by the drop.)
    fn fill(
        &mut self,
        litres: f32,
        sold: &crate::gas::Sold,
        accounts: Option<&Accounts>,
        catalogue: &Catalogue,
    ) {
        let litres = litres.min(sold.affords(self.wallet(), self.fuel_owed));
        let filled = self.shadow.fill(litres, sold.fuel);
        if sold.price > 0 && filled > 0.0 {
            self.fuel_owed += filled * sold.price as f32;
            let cents = self.fuel_owed.floor();
            self.fuel_owed -= cents;
            if cents > 0.0 {
                self.pay(-(cents as i64), accounts, catalogue);
            }
        }
    }

    /// What they can spend (cents): what's in their wallet but for what's set aside.
    pub(super) fn wallet(&self) -> i64 {
        self.money - self.buying.unwrap_or(0)
    }

    /// Whether they can pay `price` (cents), or why not.
    pub(super) fn affords(&self, price: i64) -> Result<(), String> {
        let has = self.wallet();
        if has < price {
            let (costs, has) = (crate::trade::euros(price), crate::trade::euros(has));
            return Err(format!("Not enough money: it's {costs}, you have {has}"));
        }
        Ok(())
    }

    /// Their wallet changed by `delta` cents (the database knows already).
    pub(super) fn paid(&mut self, delta: i64) {
        self.money += delta;
        self.money_changes = self.money_changes.wrapping_add(1);
    }

    /// Whether they're let in and have no car (back without one): nothing of
    /// theirs is driven, sent or collided with until they drive one out of the garage.
    pub fn carless(&self) -> bool {
        self.name.is_some() && self.shadow.spec().is_none()
    }

    /// Puts them, without a car, in the hall of the garage park `home` (its place in the
    /// shops, its marker's spot), saying `said`.
    pub(crate) fn send_home(&mut self, home: (u16, Vec2, f32), said: String) {
        self.home = Some(home);
        self.tell(&ToClient::Carless {
            garage: home.0,
            said,
        });
    }
}

/// Keeps the game clock's time of day (`Daytime`) as the frame starts, on the server's
/// elapsed time.
fn keep_time(server: Res<Server>, time: Res<Time<Real>>, mut daytime: ResMut<Daytime>) {
    let clock = server.clock;
    *daytime = Daytime {
        clock,
        seconds: clock.at(now(&time)),
        weather: server.weather,
    };
}

/// How much time a server frame may make up for at once (s): a stall of the server's
/// thread up to this long costs no step (Bevy's own limit, a quarter of a second, dropped
/// the rest: the server's steps fell behind the players' for good, and their cars were
/// pulled back as the offsets followed).
const MOST_BEHIND: f64 = 5.0;
/// A frame making up for more steps than this followed a stall of the server's own.
const STALLED: u32 = 8;

/// Reads what every player sent since the last frame before the frame's steps run, so the
/// steps a stall makes up for are driven with the inputs that came for them meanwhile:
/// the inputs are taken (`Shadow::take_inputs`, how early they came counted against the
/// step the server reaches this frame; not at all after a stall, which says nothing of
/// the way to the player), the rest is left for `receive`.
fn intake(
    (tick, catalogue): (Res<Tick>, Res<Current>),
    (time, fixed): (Res<Time<Real>>, Res<Time<Fixed>>),
    mut virtual_time: ResMut<Time<Virtual>>,
    mut peers: Query<&mut Peer>,
    mut load: ResMut<Load>,
) {
    let started = Instant::now();
    let most = Duration::from_secs_f64(MOST_BEHIND);
    if virtual_time.max_delta() != most {
        virtual_time.set_max_delta(most);
    }
    let lost = time.delta().saturating_sub(virtual_time.delta());
    if !lost.is_zero() {
        warn!(
            "The server's frame took {:.1} s: {:.1} s of steps lost",
            time.delta_secs_f64(),
            lost.as_secs_f64()
        );
    }
    // The steps this frame runs (`Time<Fixed>` takes the frame's time up after this).
    let owed = fixed.overstep() + virtual_time.delta();
    let steps = (owed.as_secs_f64() / fixed.timestep().as_secs_f64()) as u32;
    let (due, stalled) = (tick.0.wrapping_add(steps), steps > STALLED);
    let now = now(&time);
    for mut peer in &mut peers {
        let peer = &mut *peer;
        while let Some(bytes) = peer.link.receive() {
            let message = decode_with::<ToServer>(&bytes, Some(&catalogue));
            if message.is_some() {
                peer.heard = now;
            }
            match message {
                Some(ToServer::Inputs { last, inputs })
                    if peer.name.is_some() && !peer.carless() =>
                {
                    if !inputs.is_empty() {
                        peer.shadow.take_inputs(last, &inputs, due, stalled);
                    }
                }
                message => peer.inbox.push_back(message),
            }
        }
    }
    let spent = started.elapsed();
    load.add(|costs| costs.receive += spent);
}

/// A server frame taking longer than this is warned about, with what took the time (s),
/// at most once every `SLOW_EVERY` (s).
const SLOW_FRAME: f64 = 0.1;
const SLOW_EVERY: f64 = 10.0;

/// When the server's frame began and what the server's work had cost by then; when a slow
/// frame was last warned about, and how many there were since.
#[derive(Resource, Default)]
struct FrameWatch {
    began: Option<(Instant, Costs)>,
    warned: Option<Instant>,
    slow: u32,
}

fn frame_starts(mut watch: ResMut<FrameWatch>, load: Res<Load>) {
    watch.began = Some((Instant::now(), load.all.clone()));
}

/// Warns of a frame that took longer than `SLOW_FRAME` (a stall: the steps after it make
/// up for it, but a player's car waits for the server's word meanwhile), saying what of
/// `Load`'s parts took the time.
fn frame_ends(mut watch: ResMut<FrameWatch>, load: Res<Load>) {
    let Some((began, before)) = watch.began.take() else {
        return;
    };
    let took = began.elapsed();
    if took.as_secs_f64() < SLOW_FRAME {
        return;
    }
    watch.slow += 1;
    if watch
        .warned
        .is_some_and(|at| at.elapsed().as_secs_f64() < SLOW_EVERY)
    {
        return;
    }
    let (now, ms) = (&load.all, |d: Duration| d.as_secs_f64() * 1e3);
    let parts = [
        ("cars", now.cars.saturating_sub(before.cars)),
        (
            "collisions",
            now.collisions.saturating_sub(before.collisions),
        ),
        ("AI drivers", now.think.saturating_sub(before.think)),
        (
            "traffic driving",
            now.traffic.saturating_sub(before.traffic),
        ),
        (
            "traffic appearing",
            now.spawning.saturating_sub(before.spawning),
        ),
        (
            "players' messages",
            now.receive.saturating_sub(before.receive),
        ),
    ];
    let known: Duration = parts.iter().map(|(_, d)| *d).sum();
    let mut parts: Vec<String> = (parts.iter())
        .filter(|(_, d)| ms(*d) >= 1.0)
        .map(|(name, d)| format!("{name} {:.0} ms", ms(*d)))
        .collect();
    parts.push(format!("the rest {:.0} ms", ms(took.saturating_sub(known))));
    let more = match watch.slow {
        1 => String::new(),
        slow => format!("; {slow} frames over {SLOW_FRAME} s since the last warning"),
    };
    warn!(
        "A server frame took {:.0} ms ({} steps: {}){more}",
        ms(took),
        now.steps - before.steps,
        parts.join(", "),
    );
    watch.warned = Some(Instant::now());
    watch.slow = 0;
}

fn accept(
    mut commands: Commands,
    mut server: ResMut<Server>,
    mut numbers: ResMut<CarNumbers>,
    time: Res<Time<Real>>,
) {
    while let Some(link) = server.listener.accept() {
        let id = server.next_player();
        commands.spawn(Peer::new(id, numbers.take(), link, now(&time)));
    }
}

/// Takes up what every player said (read by `intake`), and lets go of the ones who left or
/// fell silent.
#[allow(clippy::too_many_arguments)]
fn receive(
    mut commands: Commands,
    (mut server, terrain, tick): (ResMut<Server>, Res<Terrain>, Res<Tick>),
    (mut baked, mut laying): (ResMut<BakedMaps>, ResMut<super::laying::Laying>),
    (network, catalogue): (Option<Res<Network>>, Res<Current>),
    time: Res<Time<Real>>,
    mut peers: Query<(Entity, &mut Peer, Option<&Realm>)>,
    mut presence: MessageWriter<Presence>,
    (mut actions, mut menu_acts): (MessageWriter<EventAction>, MessageWriter<EventMenuAct>),
    mut load: ResMut<Load>,
) {
    let started = Instant::now();
    let now = now(&time);
    // Saying hello counts: a server is full for those waiting to be let in too.
    let mut present = (peers.iter())
        .filter(|(_, p, ..)| (p.name.is_some() || p.logging_in) && p.bot.is_none())
        .count();
    // Who the database let in, or why not; and who's playing (an account plays once).
    let mut answers: HashMap<PlayerId, Result<Admitted, String>> = (server.accounts.as_mut())
        .map(|accounts| accounts.answers().into_iter().collect())
        .unwrap_or_default();
    let mut playing: HashSet<AccountId> = peers.iter().filter_map(|(_, p, ..)| p.account).collect();
    let mut names: HashSet<String> = (peers.iter())
        .filter(|(_, p, ..)| p.bot.is_none())
        .filter_map(|(_, p, ..)| Some(p.name.as_ref()?.to_lowercase()))
        .collect();
    // What everyone else has to be told afterwards.
    let mut joined = Vec::new();
    let mut left = Vec::new();
    // Chat lines, for one realm or (none) everyone.
    let mut chat: Vec<(Option<Realm>, ToClient)> = Vec::new();
    // Who wrote too much at once.
    let mut too_fast = HashSet::new();
    for (entity, mut peer, realm) in &mut peers {
        // Their car's looks, from what the server has it built of (only the hardware
        // matters to them, not the engine's maps).
        if let Some(spec) = peer
            .shadow
            .driven()
            .filter(|&spec| peer.looks_of.as_ref() != Some(spec))
        {
            let spec = spec.clone();
            peer.looks = Some(Arc::new(Looks::of(&spec.setup_with(EngineMaps::blank()))));
            peer.revision += 1;
            super::stash::tell_fit(&mut peer, &catalogue.0, &spec.car, &[]);
            peer.looks_of = Some(spec);
        }
        if let Some(answer) = answers.remove(&peer.id) {
            peer.logging_in = false;
            let answer = answer.and_then(|admitted| {
                if admitted
                    .account
                    .is_some_and(|account| playing.contains(&account))
                {
                    Err("You're already playing on this server".to_string())
                } else if names.contains(&admitted.name.to_lowercase()) {
                    Err(format!("{} is playing here already", admitted.name))
                } else {
                    Ok(admitted)
                }
            });
            match answer {
                Ok(admitted) => {
                    playing.extend(admitted.account);
                    names.insert(admitted.name.to_lowercase());
                    let (network, catalogue) = (network.as_deref(), &catalogue);
                    let name = admit(
                        &mut peer, admitted, &server, &terrain, network, catalogue, &mut baked,
                    );
                    joined.push((peer.id, name));
                }
                Err(why) => {
                    present = present.saturating_sub(1);
                    peer.tell(&ToClient::Refused(why));
                    peer.link.close();
                }
            }
        }
        while let Some(message) = peer.inbox.pop_front() {
            let Some(message) = message else {
                let why = "Your game sent something the server couldn't read";
                warn!("Player {}: {why}; dropped", peer.id);
                peer.tell(&ToClient::Refused(why.to_string()));
                peer.link.close();
                break;
            };
            match message {
                ToServer::Hello {
                    protocol,
                    map,
                    name,
                    password,
                } if peer.name.is_none() && !peer.logging_in => {
                    // On another map: told ours, to get it and say hello again on it.
                    if protocol == PROTOCOL
                        && map != terrain.fingerprint
                        && let Some(url) = &server.map_url
                    {
                        peer.tell(&ToClient::MapIs {
                            fingerprint: terrain.fingerprint,
                            url: url.clone(),
                        });
                        continue;
                    }
                    let refusal = if protocol != PROTOCOL {
                        Some(format!(
                            "The server runs version {PROTOCOL} of the game's protocol, \
                             this game version {protocol}"
                        ))
                    } else if map != terrain.fingerprint {
                        Some(NO_MAP_URL.to_string())
                    } else if present >= server.max_players {
                        Some("The server is full".to_string())
                    } else if server.accounts.is_none() {
                        // (With accounts, the database checks it.)
                        clean_name(&name).err()
                    } else {
                        None
                    };
                    // A web page behind the server is most likely an old copy from the
                    // browser's cache: say first how to get the new one. An old page
                    // shows whatever it's told, so the hint has to come from here.
                    let stale = protocol < PROTOCOL;
                    let refusal = refusal.map(|why| {
                        if stale && peer.link.browser() {
                            format!(
                                "Press Ctrl+F5 to reload the page without the browser's \
                                 cache: the server runs a newer version of the game.\n\n({why})"
                            )
                        } else {
                            why
                        }
                    });
                    if let Some(why) = refusal {
                        peer.tell(&ToClient::Refused(why));
                        peer.link.close();
                        break;
                    }
                    present += 1;
                    match server.accounts.as_mut() {
                        // Let in once the database says so.
                        Some(accounts) => {
                            accounts.login(peer.id, &name, &password);
                            peer.logging_in = true;
                        }
                        None => {
                            let given = name.trim();
                            let admitted = Admitted {
                                name: told_apart(given, &names),
                                account: None,
                                belongings: Default::default(),
                                money: crate::trade::START_MONEY,
                                tunes: Vec::new(),
                                logs: Vec::new(),
                            };
                            names.insert(admitted.name.to_lowercase());
                            let (network, catalogue) = (network.as_deref(), &catalogue);
                            let name = admit(
                                &mut peer, admitted, &server, &terrain, network, catalogue,
                                &mut baked,
                            );
                            if name != given && server.chat {
                                peer.tell(&ToClient::Chat {
                                    from: SERVER,
                                    text: format!("There's a {given} here already: you're {name}"),
                                });
                            }
                            joined.push((peer.id, name));
                        }
                    }
                }
                // Nothing else before they're let in.
                _ if peer.name.is_none() => {}
                ToServer::Hello { .. } => {}
                ToServer::EnterEvent(event) => {
                    actions.write(EventAction {
                        player: peer.id,
                        action: crate::events::round::Action::Enter(event),
                    });
                }
                ToServer::LeaveEvent => {
                    actions.write(EventAction {
                        player: peer.id,
                        action: crate::events::round::Action::Leave,
                    });
                }
                ToServer::EventAct(act) => {
                    menu_acts.write(EventMenuAct {
                        player: peer.id,
                        act,
                    });
                }
                ToServer::Chat(text) => {
                    let Some(text) = clean_chat(&text).filter(|_| server.chat) else {
                        continue;
                    };
                    let peer = &mut *peer;
                    peer.chatted.retain(|&at| now - at < CHAT_WINDOW);
                    if peer.chatted.len() >= CHAT_LINES {
                        too_fast.insert(peer.id);
                        continue;
                    }
                    peer.chatted.push_back(now);
                    chat.push((
                        Some(Realm::of(realm)),
                        ToClient::Chat {
                            from: peer.id,
                            text,
                        },
                    ));
                }
                ToServer::Work { id, works } => {
                    let shops = &server.shops;
                    let accounts = server.accounts.as_ref();
                    super::stash::work(
                        &mut peer,
                        id,
                        &works,
                        shops,
                        &catalogue.0,
                        &mut baked,
                        accounts,
                    );
                }
                ToServer::Try { id, works } => {
                    super::stash::try_out(&mut peer, id, &works, &server.shops, &catalogue.0);
                }
                ToServer::Lay { id, wanted } => {
                    let asked = (id, wanted);
                    let (shops, laying) = (&server.shops, &mut laying);
                    super::laying::ask(&mut peer, entity, asked, laying, shops, &catalogue.0);
                }
                ToServer::BakeFor { parts } => {
                    super::trials::ask(&mut peer, &parts, &mut baked);
                }
                ToServer::Maps { fingerprint } => {
                    // The stock ones, or those baked here for a player's car.
                    let text = store::packed(fingerprint).or_else(|| baked.packed(fingerprint));
                    peer.tell(&ToClient::Maps {
                        fingerprint,
                        text: text.map(super::wire::Blob),
                    });
                }
                ToServer::Model { fingerprint } => {
                    let text = crate::catalogue::models::packed(fingerprint);
                    peer.tell(&ToClient::Model {
                        fingerprint,
                        text: text.map(super::wire::Blob),
                    });
                }
                ToServer::Buy { trim, trade_in } => {
                    let shops = &server.shops;
                    let bought = super::stash::buy(
                        &mut peer,
                        trim,
                        trade_in,
                        server.trust_placements,
                        shops,
                        &catalogue.0,
                        &mut baked,
                    );
                    if let Ok(name) = &bought {
                        info!("Player {} bought a {name}", peer.id);
                    }
                    super::stash::tell(&mut peer, shops, bought.err());
                }
                ToServer::Stash(stash) => {
                    super::stash::act(&mut peer, stash, &server.shops, &catalogue, &mut baked);
                }
                ToServer::Trade(trade) => {
                    let server = &mut *server;
                    let mut desk = super::trading::Desk {
                        shops: &server.shops,
                        stocks: &mut server.stocks,
                        accounts: server.accounts.as_ref(),
                        catalogue: &catalogue.0,
                        baked: &mut baked,
                        now,
                    };
                    super::trading::trade(&mut peer, trade, &mut desk);
                }
                ToServer::Rescue { to } => {
                    let to = server.shops.get(usize::from(to));
                    let to = to.filter(|shop| shop.kind.rescues());
                    if Realm::of(realm) != Realm::NORMAL {
                        // (The round's rules say who's rescued: `Round::reset_rule`.)
                        let why = "No special rescue out of an event".to_string();
                        super::stash::tell(&mut peer, &server.shops, Some(why));
                    } else if let Some(shop) = to {
                        peer.shadow.special_rescue(&terrain, shop.at, shop.yaw());
                    }
                }
                ToServer::Here => {}
                ToServer::Follow { player } => peer.follow_asked = Some(player),
                ToServer::Travel { to } => peer.travel_asked = Some(to),
                ToServer::TripReady => peer.shadow.trip_ready(),
                ToServer::LaptopTune(ecu) => {
                    super::stash::laptop_tune(&mut peer, *ecu, &catalogue.0, now);
                }
                ToServer::Adjust { at, knob, value } => {
                    super::stash::adjust(&mut peer, at, knob, value, &catalogue.0);
                }
                ToServer::Tune(act) => {
                    let accounts = server.accounts.as_ref();
                    tune(&mut peer, act, accounts);
                }
                ToServer::Log(ask) => {
                    super::logging::ask(&mut peer, ask, server.accounts.as_ref());
                }
                // (A car they don't have.)
                ToServer::Inputs { .. }
                | ToServer::Fill { .. }
                | ToServer::Put { .. }
                | ToServer::PutSpec { .. }
                | ToServer::Dyno(_)
                    if peer.carless() => {}
                ToServer::Dyno(ask) => peer.shadow.dyno(ask),
                // (Those that came before the player was let in, or had a car: `intake`
                // takes the rest.)
                ToServer::Inputs { last, inputs } => {
                    if !inputs.is_empty() {
                        peer.shadow.take_inputs(last, &inputs, tick.0, false);
                    }
                }
                ToServer::Fill { grade, litres } => {
                    let station = peer.at_shop().and_then(|at| server.shops.get(at));
                    let sold = crate::gas::GRADES.get(usize::from(grade));
                    if let Some(sold) = sold.filter(|sold| station.is_some_and(|s| sold.at(s))) {
                        peer.fill(litres, sold, server.accounts.as_ref(), &catalogue.0);
                    }
                }
                ToServer::Put { state } => {
                    if server.trust_placements {
                        peer.shadow.put_state(&state);
                    }
                }
                ToServer::PutSpec { spec } => {
                    if server.trust_placements {
                        super::stash::drive(&mut peer, *spec, &mut baked);
                    }
                }
            }
        }
        let silent = now - peer.heard;
        if !peer.link.is_open() || silent > TIMEOUT {
            if let Some(name) = &peer.name {
                info!("{name} left (player {})", peer.id);
                left.push((peer.id, name.clone()));
            }
            let server = &mut *server;
            if peer.market_waiting > 0
                && let Some(accounts) = server.accounts.as_mut()
            {
                // What the marketplace did for them, before what they own is saved.
                accounts.flush(std::time::Duration::from_secs(2));
                for (_, reply) in accounts.market(Some(peer.id)) {
                    super::trading::answered(&mut peer, reply, None, &server.shops, &catalogue);
                }
            }
            if let (Some(accounts), Some(account)) = (&server.accounts, peer.account) {
                save(&mut peer, accounts, &catalogue);
                accounts.release(account);
            }
            commands.entity(entity).despawn();
        } else if silent > FROZEN || peer.state.is_none() {
            commands.entity(entity).remove::<(Anchor, Visitor)>();
        } else {
            commands.entity(entity).insert(Anchor);
        }
    }

    // Let in, but gone meanwhile: their account is free again.
    if let Some(accounts) = &server.accounts {
        for admitted in answers.into_values().flatten() {
            if let Some(account) = admitted.account {
                accounts.release(account);
            }
        }
    }

    // Everyone hears of who joined and who left; the new ones of everyone there.
    for (id, name) in &joined {
        for (_, mut peer, ..) in &mut peers {
            if peer.name.is_none() || peer.id == *id {
                continue;
            }
            peer.tell(&ToClient::Joined {
                id: *id,
                name: name.clone(),
                ai: false,
            });
        }
    }
    // (AI players are listed by `list_bots`.)
    let present: Vec<(PlayerId, String)> = (peers.iter())
        .filter(|(_, peer, ..)| peer.bot.is_none())
        .filter_map(|(_, peer, ..)| Some((peer.id, peer.name.clone()?)))
        .collect();
    for (id, _) in &joined {
        for (_, mut peer, ..) in &mut peers {
            if peer.id != *id {
                continue;
            }
            for (other, name) in present.iter().filter(|(other, _)| other != id) {
                peer.tell(&ToClient::Joined {
                    id: *other,
                    name: name.clone(),
                    ai: false,
                });
            }
        }
    }
    // In the chat: who joined (not told themselves) and who left.
    if server.chat {
        for (id, name) in &joined {
            let line = ToClient::Chat {
                from: SERVER,
                text: format!("{name} joined"),
            };
            for (_, mut peer, ..) in &mut peers {
                if peer.name.is_some() && peer.id != *id {
                    peer.tell(&line);
                }
            }
        }
        for (_, name) in &left {
            chat.push((
                None,
                ToClient::Chat {
                    from: SERVER,
                    text: format!("{name} left"),
                },
            ));
        }
    }
    // Everyone there hears the chat of their realm, and then the ones held back why.
    for (_, mut peer, realm) in &mut peers {
        if peer.name.is_none() || left.iter().any(|(id, _)| *id == peer.id) {
            continue;
        }
        let realm = Realm::of(realm);
        for (_, line) in chat.iter().filter(|(r, _)| r.is_none_or(|r| r == realm)) {
            peer.tell(line);
        }
        if too_fast.contains(&peer.id) {
            peer.tell(&ToClient::Chat {
                from: SERVER,
                text: "Not so fast: wait a few seconds".to_string(),
            });
        }
    }
    // The ones who left are still there until the commands run.
    let players = present.len() - left.len();
    for (_, name) in &joined {
        presence.write(Presence {
            name: name.clone(),
            joined: true,
            players,
        });
    }
    for (id, name) in left {
        presence.write(Presence {
            name,
            joined: false,
            players,
        });
        for (_, mut peer, ..) in &mut peers {
            if peer.name.is_some() && peer.id != id {
                peer.tell(&ToClient::Left { id });
            }
        }
    }
    let spent = started.elapsed();
    load.add(|costs| costs.receive += spent);
}

/// Lets a player in: where their car starts, what there is, the car (as saved, or the
/// start car) and where the shops and events are. Their name.
fn admit(
    peer: &mut Peer,
    admitted: Admitted,
    server: &Server,
    terrain: &Terrain,
    network: Option<&Network>,
    catalogue: &Current,
    baked: &mut BakedMaps,
) -> String {
    let Admitted {
        name,
        account,
        belongings,
        money,
        tunes,
        logs,
    } = admitted;
    info!("{name} joined (player {})", peer.id);
    let id = peer.id;
    // Their car starts by the spawn (on a spot of its own in a lane or on a parking lot,
    // where there are roads).
    let markers = server.marker_points();
    let spot = network.and_then(|network| join_spot(terrain, network, &server.spawn, &markers, id));
    let (at, yaw) = spot.unwrap_or((server.spawn.at, 0.0));
    let spot = Spot {
        at,
        yaw,
        parked: true,
        hold: 0.0,
        start: false,
    };
    peer.shadow.put(terrain, spot);
    let car_id = peer.car;
    peer.tell(&ToClient::Welcome {
        you: id,
        name: name.clone(),
        car: car_id,
        chat: server.chat,
    });
    // What there is, and the car they start in: theirs as saved, else the start car.
    peer.tell(&ToClient::Catalogue(catalogue.0.clone()));
    let (saved, owned) = super::stash::read(&catalogue.0, &belongings, &name);
    peer.owned = owned;
    peer.owned_saved = peer.owned.revision;
    if peer.owned.send_home_from_shops_not_keeping(&server.shops) {
        info!("{name}: parts held at shops that don't keep parts went to the garage");
        peer.owned.touch();
    }
    peer.money = money;
    peer.tunes = tunes.into_iter().collect();
    tell_tunes(peer);
    peer.logging.saved = logs;
    super::logging::tell(peer, None);
    // Without a car driven, but cars of their own in the garage: they're back in the
    // garage park's hall without one. A new player (nothing at all) gets the start car.
    let owns_cars = !peer.owned.cars.is_empty();
    let home = (saved.is_none() && owns_cars)
        .then(|| server.garage_near(server.spawn.at))
        .flatten();
    if home.is_none() {
        let (spec, condition) = saved.unwrap_or_else(|| {
            let spec = CarSpec::of(&CarSetup::start_car(catalogue));
            let condition = super::stash::new_condition(catalogue, &spec);
            (spec, condition)
        });
        peer.shadow.set_another(spec.clone(), condition, baked);
        peer.tell(&ToClient::YourCar(Box::new(spec)));
    }
    peer.tell(&ToClient::Shops(server.shops.clone()));
    super::stash::tell(peer, &server.shops, None);
    peer.tell(&ToClient::Events(
        server.events.iter().map(Event::listed).collect(),
    ));
    peer.tell(&ToClient::Travel {
        points: server.travel.clone(),
        rocket: crate::catalogue::models::fingerprint("rocket"),
    });
    peer.account = account;
    peer.name = Some(name.clone());
    if let Some(home) = home {
        info!("{name} has no car: in the garage park");
        peer.send_home(home, NO_CAR.to_string());
    }
    name
}

/// What a player back without a car is told in the garage park's hall.
const NO_CAR: &str = "You have no car: pick one of yours to drive out in";

/// Saves what `peer` owns, if they have an account: everything if anything but their car
/// driven changed since it was last saved, else that car.
fn save(peer: &mut Peer, accounts: &Accounts, catalogue: &Catalogue) {
    let Some(account) = peer.account else {
        return;
    };
    // (While the marketplace has things to answer, the database knows better.)
    if peer.owned.revision != peer.owned_saved && peer.market_waiting == 0 {
        accounts.save_all(account, super::stash::belongings(peer, catalogue));
        peer.owned_saved = peer.owned.revision;
    } else if let Some((spec, condition)) = peer.shadow.whole() {
        accounts.save(account, crate::saved::write(catalogue, &spec, &condition));
    }
}

/// Lists the AI players (a race's AI drivers, a drag race's opponent) to everyone let in,
/// as players marked as AI (`ToClient::Joined`'s `ai`), while they're there: their names
/// on the map and in the bar. `told`: each one's name and whom it was told to.
fn list_bots(
    mut peers: Query<&mut Peer>,
    mut told: Local<HashMap<PlayerId, (String, HashSet<PlayerId>)>>,
) {
    let bots: HashMap<PlayerId, String> = (peers.iter())
        .filter(|peer| peer.bot.is_some())
        .filter_map(|peer| Some((peer.id, peer.name.clone()?)))
        .collect();
    let mut gone = Vec::new();
    told.retain(|id, (_, to)| {
        let here = bots.contains_key(id);
        if !here {
            gone.push((*id, std::mem::take(to)));
        }
        here
    });
    for (id, name) in &bots {
        told.entry(*id)
            .or_insert_with(|| (name.clone(), HashSet::new()));
    }
    if gone.is_empty() && bots.is_empty() {
        return;
    }
    for mut peer in &mut peers {
        if peer.bot.is_some() || peer.name.is_none() {
            continue;
        }
        for (id, to) in &gone {
            if to.contains(&peer.id) {
                peer.tell(&ToClient::Left { id: *id });
            }
        }
        for (id, (name, to)) in told.iter_mut() {
            if to.insert(peer.id) {
                peer.tell(&ToClient::Joined {
                    id: *id,
                    name: name.clone(),
                    ai: true,
                });
            }
        }
    }
}

/// Keeps what players have: their cars saved now and then, their accounts' locks
/// refreshed.
fn keep(
    mut server: ResMut<Server>,
    mut peers: Query<&mut Peer>,
    catalogue: Res<Current>,
    time: Res<Time<Real>>,
) {
    let now = now(&time);
    let server = &mut *server;
    let Some(accounts) = &mut server.accounts else {
        return;
    };
    // The wallets as the database has them (players on other instances may have paid into
    // them), unless the server changed them since it asked.
    for balances in accounts.balances() {
        for (account, money) in balances {
            let asked = server.asked_money.get(&account).copied();
            let peer = peers.iter_mut().find(|peer| peer.account == Some(account));
            if let Some(mut peer) = peer
                && asked == Some(peer.money_changes)
                && peer.money != money
            {
                peer.money = money;
                super::stash::tell(&mut peer, &server.shops, None);
            }
        }
    }
    if now - server.refreshed >= super::accounts::REFRESH.as_secs_f64() {
        server.refreshed = now;
        let playing: Vec<AccountId> = peers.iter().filter_map(|peer| peer.account).collect();
        server.asked_money = (peers.iter())
            .filter_map(|peer| Some((peer.account?, peer.money_changes)))
            .collect();
        if !playing.is_empty() {
            accounts.refresh(playing);
        }
    }
    if now - server.saved >= SAVE_EVERY {
        server.saved = now;
        for mut peer in &mut peers {
            save(&mut peer, accounts, &catalogue);
        }
    }
}

/// What the database did at the marketplace for players: each told, and a seller playing
/// here paid at once (one elsewhere sees it with the next refresh of the wallets).
fn market(mut server: ResMut<Server>, mut peers: Query<&mut Peer>, catalogue: Res<Current>) {
    let server = &mut *server;
    let Some(accounts) = server.accounts.as_mut() else {
        return;
    };
    for (player, reply) in accounts.market(None) {
        // (Gone meanwhile: the database has done it all.)
        let Some(mut peer) = peers.iter_mut().find(|peer| peer.id == player) else {
            continue;
        };
        let sold =
            super::trading::answered(&mut peer, reply, Some(accounts), &server.shops, &catalogue);
        let Some(sold) = sold else {
            continue;
        };
        let seller = peers.iter_mut().find(|p| p.account == Some(sold.seller));
        if let Some(mut seller) = seller {
            seller.paid(sold.price);
            super::stash::tell(&mut seller, &server.shops, None);
            seller.tell(&ToClient::Chat {
                from: SERVER,
                text: format!(
                    "Your {} was sold at the marketplace for {}",
                    sold.what,
                    crate::trade::euros(sold.price)
                ),
            });
        }
    }
}

/// A marker on the map, and the shop's place in the list if it's a shop's.
pub type Marker = (Vec2, Option<usize>);

/// A car stopped on a shop's or event's marker (`shops::MARKER_STOPPED`) is a ghost until
/// this far from it (m): a little farther than the game lets go.
pub const MARKER_LEAVE: f32 = 9.0;

/// Which players' cars are ghosts, which nothing collides with, by the server's word: a
/// car the rescue helicopter has, one whose driver is away in a shop's room, one stopped
/// on a shop's or event's marker (several use them at once) until it's driven off, one in
/// an event's lobby; and a ghost stays one until it overlaps nobody. Traffic drives
/// through ghosts (they're no `Visitor`).
fn haunt(
    mut commands: Commands,
    (server, rounds): (Res<Server>, Res<Rounds>),
    mut markers: Local<Option<Vec<Marker>>>,
    mut peers: Query<(Entity, &mut Peer, Option<&Realm>)>,
    traffic: Query<(&TrafficCar, Option<&Realm>)>,
) {
    // Each marker, and its shop's place in the list if it's a shop's.
    let markers = markers.get_or_insert_with(|| server.markers());
    let in_lobby: HashSet<PlayerId> = (rounds.iter())
        .filter(|round| !round.running())
        .flat_map(|round| round.players.iter().copied())
        .collect();
    // Every car's box where the server has it, by realm.
    let mut boxes: Vec<(Option<Entity>, Realm, Obb)> = Vec::new();
    for (entity, peer, realm) in &peers {
        if let Some(car) = peer.shadow.car() {
            let hull = car.setup.hull.placed(car.body.position, car.body.rotation);
            boxes.push((Some(entity), Realm::of(realm), hull));
        }
    }
    for (car, realm) in &traffic {
        let hull = car.hull.placed(car.body.position, car.body.rotation);
        boxes.push((None, Realm::of(realm), hull));
    }
    for (entity, mut peer, realm) in &mut peers {
        let peer = &mut *peer;
        let Some(car) = peer.shadow.car() else {
            continue;
        };
        let p = car.body.position.xz();
        // (An event's round has no shops or markers.)
        let in_round = Realm::of(realm) != Realm::NORMAL;
        if in_round || (peer.at_marker).is_some_and(|(marker, _)| marker.distance(p) > MARKER_LEAVE)
        {
            peer.at_marker = None;
        }
        if car.body.velocity.length() < crate::shops::MARKER_STOPPED
            && peer.at_marker.is_none()
            && !in_round
        {
            peer.at_marker = (markers.iter())
                .find(|(m, _)| m.distance(p) < crate::shops::MARKER_RADIUS)
                .copied();
        }
        let hull = car.setup.hull.placed(car.body.position, car.body.rotation);
        let overlapping = || {
            (boxes.iter()).any(|(other, r, placed)| {
                *other != Some(entity) && *r == Realm::of(realm) && hull.contact(placed).is_some()
            })
        };
        let ghost = peer.shadow.taken()
            || peer.shadow.away()
            || peer.at_marker.is_some()
            || in_lobby.contains(&peer.id)
            || (peer.ghost && overlapping());
        if ghost && !peer.ghost {
            commands.entity(entity).remove::<Visitor>();
        }
        peer.ghost = ghost;
        let shop = peer.at_shop().and_then(|i| server.shops.get(i));
        peer.shadow.refuel = shop.is_some_and(|shop| shop.kind == ShopKind::Gas);
        peer.shadow.at_dyno = shop.is_some_and(|shop| shop.kind == ShopKind::Dyno);
    }
}

/// How often each player is told how early their inputs come (s).
const PACE_EVERY: f64 = 0.25;

/// Saves or deletes a player's tune (with their account, in the database too), and tells
/// them their tunes.
fn tune(peer: &mut Peer, act: crate::tunes::TuneAct, accounts: Option<&Accounts>) {
    use crate::tunes::{MOST_TUNES, TuneAct, clean_name};
    let (name, text) = match act {
        TuneAct::Save(tune) => (tune.name, Some(tune.text)),
        TuneAct::Delete { name } => (name, None),
    };
    let Some(name) = clean_name(&name) else {
        return;
    };
    match &text {
        Some(_) if !peer.tunes.contains_key(&name) && peer.tunes.len() >= MOST_TUNES => {}
        Some(text) => {
            peer.tunes.insert(name.clone(), text.clone());
        }
        None => {
            peer.tunes.remove(&name);
        }
    }
    if let (Some(accounts), Some(account)) = (accounts, peer.account)
        && text.as_ref().is_none_or(|_| peer.tunes.contains_key(&name))
    {
        accounts.tune(account, name, text);
    }
    tell_tunes(peer);
}

/// Tells a player their tunes.
fn tell_tunes(peer: &mut Peer) {
    let tunes = (peer.tunes.iter())
        .map(|(name, text)| crate::tunes::Tune {
            name: name.clone(),
            text: text.clone(),
        })
        .collect();
    peer.tell(&ToClient::Tunes(tunes));
}

/// The cars about the AI drivers, gathered anew each step (`think`): the players' and the traffic in
/// their worlds, and those of each near one of them.
#[derive(Default)]
struct About {
    cars: Vec<(Realm, PlayerId, Other)>,
    driving: Vec<(Realm, Vehicle)>,
    near: Vec<Other>,
    by: Vec<Vehicle>,
}

/// The AI drivers think: each one's car gets its input for the coming step, from its
/// state now (before `step_shadows` drives it) and the other racers' cars near it in its
/// world, unless they're ghosts or cars don't collide. (A race with AI drivers has no
/// traffic.)
fn think(
    tick: Res<Tick>,
    (time, fixed, terrain): (Res<Time<Real>>, Res<Time<Fixed>>, Res<Terrain>),
    rounds: Res<Rounds>,
    mut peers: Query<(&mut Peer, Option<&Realm>)>,
    traffic: Query<(&crate::traffic::TrafficCar, Option<&Realm>)>,
    mut about: Local<About>,
    mut load: ResMut<Load>,
) {
    let About {
        cars,
        driving,
        near,
        by,
    } = &mut *about;
    // The worlds AI drivers are in (few: one per race with them), and every car there.
    let mut realms: Vec<Realm> = Vec::new();
    for (peer, realm) in &peers {
        if peer.bot.is_some() && !realms.contains(&Realm::of(realm)) {
            realms.push(Realm::of(realm));
        }
    }
    if realms.is_empty() {
        return;
    }
    let (started, mut bots) = (Instant::now(), 0);
    cars.clear();
    // (The hunt's and Infected's AI cars think together.)
    for &realm in &realms {
        let Some((mind, round)) = rounds.mind_in(realm) else {
            continue;
        };
        let there = (peers.iter())
            .filter(|(peer, at)| Realm::of(*at) == realm && !peer.ghost)
            .filter_map(|(peer, _)| {
                let car = peer.shadow.latest()?;
                let seen = Seen {
                    id: peer.id,
                    chases: round.chases(peer.id),
                    ai: peer.bot.is_some(),
                    car: Other::of(&car.body, &car.setup.hull),
                    height: car.body.position.y,
                };
                let wet = car.climate.map_or(0.0, |climate| climate.now().1);
                Some((seen, &car.setup, wet))
            });
        if let Ok(mut mind) = mind.lock() {
            mind.see(there);
        }
    }
    for (peer, realm) in &peers {
        let realm = Realm::of(realm);
        if let Some(car) = peer.shadow.latest().filter(|_| realms.contains(&realm))
            && !peer.ghost
        {
            cars.push((realm, peer.id, Other::of(&car.body, &car.setup.hull)));
        }
    }
    // (The traffic there, once for all of them.)
    driving.clear();
    driving.extend(
        (traffic.iter())
            .map(|(car, realm)| (car, Realm::of(realm)))
            .filter(|(_, realm)| realms.contains(realm))
            .map(|(car, realm)| {
                let vehicle = Vehicle {
                    car: Other::of(&car.body, &car.hull),
                    height: car.body.position.y,
                    signals: car.signals(),
                };
                (realm, vehicle)
            }),
    );
    for (mut peer, realm) in &mut peers {
        let peer = &mut *peer;
        let Some(bot) = &mut peer.bot else {
            continue;
        };
        let realm = Realm::of(realm);
        let collide = rounds.players_collide(realm);
        let (me, resets, taken) = (
            peer.id,
            peer.shadow.rule != ResetRule::Never,
            peer.shadow.taken(),
        );
        if let Some(car) = peer.shadow.latest_mut() {
            let at = car.body.position.xz();
            near.clear();
            near.extend(
                (cars.iter())
                    .filter(|(r, id, other)| {
                        collide
                            && *r == realm
                            && *id != me
                            && other.at.distance_squared(at) < SEE * SEE
                    })
                    .map(|(.., other)| *other),
            );
            by.clear();
            by.extend(
                (driving.iter())
                    .filter(|(r, there)| {
                        *r == realm
                            && there.car.at.distance_squared(at) < by_road::NEAR * by_road::NEAR
                    })
                    .map(|(_, there)| *there),
            );
            // (The coming step ends a step after this stamp: `step_shadows`.)
            let sense = Sense {
                others: near,
                traffic: by,
                resets,
                taken,
                now: super::stamp(&time, &fixed),
                terrain: Some(&terrain),
            };
            let input = bot.drive(car, &sense);
            peer.shadow.drive_now(tick.0.wrapping_add(1), input);
            bots += 1;
        }
    }
    let think = started.elapsed();
    load.add(|costs| {
        costs.think += think;
        costs.bots += bots;
    });
}

/// What the server's steps cost: since the last log (`since`, s; logged every
/// `LOAD_REPORT` seconds), and since it started (for tests: `all`).
#[derive(Resource, Default, Debug, Clone)]
pub struct Load {
    since: f64,
    last: Costs,
    pub all: Costs,
}

impl Load {
    pub(crate) fn add(&mut self, add: impl Fn(&mut Costs)) {
        add(&mut self.last);
        add(&mut self.all);
    }
}

/// What server steps cost: how many, the time spent stepping the players' and AI drivers'
/// cars (and how many car steps), letting them collide with each other and the traffic,
/// the AI drivers thinking (and how many thinks), and the traffic driving (and how many
/// traffic car steps).
#[derive(Default, Debug, Clone)]
pub struct Costs {
    pub steps: u32,
    pub cars: Duration,
    pub car_steps: u32,
    pub collisions: Duration,
    pub think: Duration,
    pub bots: u32,
    pub traffic: Duration,
    pub traffic_steps: u32,
    /// Not per step: reading and taking up what players sent (`intake`, `receive`), and
    /// traffic appearing and going (`traffic::spawn::populate`).
    pub receive: Duration,
    pub spawning: Duration,
}

impl Costs {
    /// Microseconds a step for `part` (over `self.steps`).
    pub fn per_step(&self, part: Duration) -> f64 {
        part.as_secs_f64() * 1e6 / f64::from(self.steps.max(1))
    }

    /// The whole of it a step (µs).
    pub fn total(&self) -> f64 {
        self.per_step(self.cars + self.collisions + self.think + self.traffic)
    }

    fn report(&self) -> String {
        let steps = f64::from(self.steps.max(1));
        format!(
            "{} server steps, {:.0} µs each ({:.0} % of the thread at {} a second): cars {:.0} \
             ({:.1} at once), collisions {:.0}, AI drivers {:.0} ({:.1}), traffic {:.0} ({:.1})",
            self.steps,
            self.total(),
            self.total() * 1e-6 * crate::sim::CHASSIS_HZ * 100.0,
            crate::sim::CHASSIS_HZ,
            self.per_step(self.cars),
            f64::from(self.car_steps) / steps,
            self.per_step(self.collisions),
            self.per_step(self.think),
            f64::from(self.bots) / steps,
            self.per_step(self.traffic),
            f64::from(self.traffic_steps) / steps,
        )
    }
}

/// Players' cars that touched on the server since the events last looked (pairs of
/// players, each once): what a car hunt's tag is.
#[derive(Resource, Default)]
pub struct Contacts(pub Vec<(PlayerId, PlayerId)>);

/// A server step: drives each player's car on the server one step (see `shadow`), in the
/// wakes of the cars about (see `slipstream`): a player's in those of the states sent
/// them a little before (`drafting`, as their game has them), an AI driver's in those of
/// the cars as the step starts (players' and AI drivers' cars, neither a ghost, the same
/// as they collide, and the traffic, in the same world); then lets them meet: players' cars push each other (in the same world, neither a
/// ghost, not in a race without collisions), and push themselves off the traffic, which
/// moves itself (`traffic::step`) against where the players' cars are (`Visitor`).
#[allow(clippy::type_complexity)]
fn step_shadows(
    mut tick: ResMut<Tick>,
    (mut contacts, mut load): (ResMut<Contacts>, ResMut<Load>),
    (time, fixed): (Res<Time<Real>>, Res<Time<Fixed>>),
    (terrain, rounds, lines): (Res<Terrain>, Res<Rounds>, Res<Lines>),
    (daytime, weather, railway): (
        Res<Daytime>,
        Res<crate::weather::Realms>,
        Option<Res<crate::rail::Railway>>,
    ),
    mut peers: Query<(Entity, &mut Peer, Option<&Realm>, Option<&mut Visitor>)>,
    traffic: Query<(&TrafficCar, Option<&Realm>)>,
) {
    tick.0 = tick.0.wrapping_add(1);
    // When this step ends, on the clock the cars' states are stamped on (the traffic's
    // step comes after the players' cars', within the same step).
    let end = super::stamp(&time, &fixed);
    let begin = end - f64::from(crate::sim::STEP);
    let (started, mut car_steps) = (Instant::now(), 0);
    let solid = |peer: &Peer| peer.state.is_some() && !peer.ghost;
    // The players' cars as the step starts, each leaving a wake for the AI drivers.
    let wakes: Vec<(Entity, Realm, RigidBody, Obb)> = (peers.iter())
        .filter(|(_, peer, ..)| solid(peer))
        .filter_map(|(entity, peer, realm, _)| {
            let car = peer.shadow.car()?;
            Some((entity, Realm::of(realm), car.body.clone(), car.setup.hull))
        })
        .collect();
    for (entity, mut peer, realm, _) in &mut peers {
        if peer.shadow.car().is_some() {
            car_steps += 1;
        }
        let realm = Realm::of(realm);
        // The barriers of the race running in its realm, or the fence of the Infected.
        peer.shadow.barriers = rounds.barriers_in(realm, &lines);
        // Its realm's weather as the step starts (an event's round's own, or the world's).
        let timeline = weather.in_realm(realm, daytime.weather);
        peer.shadow.climate = Some(Climate::of(timeline, &daytime.clock, begin));
        // A ghost meets no wake; players' cars only where they collide.
        let peer = &mut *peer;
        let stepped = if peer.ghost {
            peer.shadow.step(tick.0, end, &terrain, |_| Vec::new())
        } else if peer.bot.is_some() {
            let players = rounds.players_collide(realm);
            let players = (wakes.iter())
                .filter(|(other, at, ..)| players && *other != entity && *at == realm)
                .map(|(_, _, body, hull)| (body.clone(), *hull));
            let traffic = (traffic.iter())
                .filter(|(_, at)| Realm::of(*at) == realm)
                .map(|(car, _)| (car.body.clone(), car.hull));
            let others: Vec<_> = players.chain(traffic).collect();
            peer.shadow.step(tick.0, end, &terrain, |_| others.clone())
        } else {
            let wakes = &peer.wakes;
            peer.shadow
                .step(tick.0, end, &terrain, |step| wakes.at(step, None))
        };
        super::logging::step(peer, stepped);
        // A drag racer's car is timed at every step.
        if let (true, Some(timed), Some(car)) = (stepped, &mut peer.timed, peer.shadow.latest()) {
            timed.step(car, end);
        }
    }
    let stepped = Instant::now();
    // The trains as the step ends (in every realm: they're the map's), as the players'
    // games have them (`crate::rail`).
    let trains = (railway.as_deref())
        .map(|railway| railway.trains(&terrain, &daytime.clock, end))
        .unwrap_or_default();
    let train_hull = crate::rail::Train::hull();
    let mut pairs = peers.iter_combinations_mut();
    while let Some([(_, mut a, ra, _), (_, mut b, rb, _)]) = pairs.fetch_next() {
        let realm = Realm::of(ra);
        if realm != Realm::of(rb) || !solid(&a) || !solid(&b) || !rounds.players_collide(realm) {
            continue;
        }
        let (ida, idb) = (a.id, b.id);
        if let (Some(a), Some(b)) = (a.shadow.car_mut(), b.shadow.car_mut())
            && crate::sim::collide_cars(a, b, crate::sim::STEP)
            && !contacts.0.contains(&(ida, idb))
        {
            contacts.0.push((ida, idb));
        }
    }
    let mut finishing = Duration::ZERO;
    for (_, mut peer, realm, visitor) in &mut peers {
        let solid = solid(&peer);
        if let Some(car) = peer.shadow.car_mut().filter(|_| solid) {
            let near = (traffic.iter())
                .filter(|(_, r)| Realm::of(*r) == Realm::of(realm))
                .map(|(other, _)| (&other.body, &other.hull))
                .chain(trains.iter().map(|train| (&train.body, &train_hull)));
            crate::sim::push_off(car, near, crate::sim::STEP, |car, _, impulse, _| {
                car.knocks += impulse / car.body.mass;
            });
        }
        let finish = Instant::now();
        peer.shadow.finish_step(&terrain);
        finishing += finish.elapsed();
        if let (Some(mut visitor), Some(car)) = (visitor, peer.shadow.car()) {
            visitor.body = car.body.clone();
            visitor.horn = car.controls.horn;
        }
    }
    let collisions = stepped.elapsed().saturating_sub(finishing);
    let cars = stepped - started + finishing;
    load.add(|costs| {
        costs.steps += 1;
        costs.car_steps += car_steps;
        costs.cars += cars;
        costs.collisions += collisions;
    });
    let now = now(&time);
    if now - load.since >= LOAD_REPORT {
        if load.last.car_steps > 0 {
            info!("{}", load.last.report());
        }
        load.since = now;
        load.last = Costs::default();
    }
}

/// Between server frames: players' cars started and their maps baked, their latest
/// states taken for everything else on the server (traffic driving round them, the
/// events, sending), and each player told now and then how early their inputs come.
#[allow(clippy::type_complexity)]
fn run_shadows(
    mut commands: Commands,
    (terrain, tick): (Res<Terrain>, Res<Tick>),
    (time, fixed): (Res<Time<Real>>, Res<Time<Fixed>>),
    mut baked: ResMut<BakedMaps>,
    mut paced: Local<f64>,
    mut peers: Query<(Entity, &mut Peer, Option<&mut Transform>, Has<Visitor>)>,
) {
    let now = now(&time);
    let pace = now - *paced >= PACE_EVERY;
    if pace {
        *paced = now;
    }
    let stamp = super::stamp(&time, &fixed);
    for (entity, mut peer, transform, visitor) in &mut peers {
        let peer = &mut *peer;
        if let Some(name) = &peer.name {
            peer.shadow
                .update(&terrain, &mut baked, (tick.0, stamp), now, name);
        }
        peer.state = state_of(peer, stamp);
        if let Some(car) = peer.shadow.latest() {
            // (On a quick travel, traffic drives round the nearer end, not the sky.)
            let position = peer.shadow.interest().unwrap_or(car.body.position);
            let at = Transform::from_translation(position).with_rotation(car.body.rotation);
            match transform {
                Some(mut transform) => {
                    transform.set_if_neq(at);
                }
                None => {
                    commands.entity(entity).insert(at);
                }
            }
        }
        // Traffic drives round their car (not a ghost, nor one the player stopped driving).
        if let Some(car) = peer.shadow.car().filter(|_| !visitor && !peer.ghost) {
            commands.entity(entity).insert(Visitor {
                body: car.body.clone(),
                hull: car.setup.hull,
                horn: car.controls.horn,
            });
        }
        if peer.shadow.take_switched()
            && let Some(spec) = peer.shadow.driven().cloned()
        {
            // A change that waited for its engine's maps is made now.
            peer.tell(&ToClient::YourCar(Box::new(spec)));
        }
        if let Some(yours) = peer.shadow.take_yours() {
            peer.tell(&ToClient::Yours(yours));
        }
        for said in peer.shadow.take_said() {
            peer.tell(&ToClient::Dyno(said));
        }
        if pace && let Some(early) = peer.shadow.take_early() {
            let early = early.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            peer.tell(&ToClient::Pace { early });
        }
    }
}

/// A player's car as the server has it now, stamped `stamp` (none without one).
fn state_of(peer: &Peer, stamp: f64) -> Option<CarState> {
    peer.shadow.latest().map(|car| CarState {
        time: stamp,
        position: car.body.position,
        rotation: car.body.rotation,
        velocity: car.body.velocity,
        angular_velocity: car.body.angular_velocity,
        motion: Motion::of(car),
        ghost: peer.ghost,
        scripted: peer.shadow.taken(),
        // (Where players collide is `send`'s to say.)
        wake: !peer.ghost && peer.shadow.car().is_some(),
        heli: peer.shadow.heli(stamp),
        rocket: peer.shadow.rocket(),
    })
}

/// Sends each player the states of the cars near them (with their looks and name when
/// they're new to them or changed), each as often as its distance asks for, the traffic's
/// and the other players' alike; and every `1 / MAP_RATE` seconds the players on their
/// map; and the game clock to a player let in, and again every `TELL_EVERY`.
#[allow(clippy::type_complexity)]
fn send(
    mut server: ResMut<Server>,
    time: Res<Time<Real>>,
    fixed: Res<Time<Fixed>>,
    rounds: Res<Rounds>,
    realms: Res<crate::weather::Realms>,
    mut peers: Query<(&mut Peer, Option<&Realm>)>,
    traffic: Query<(&TrafficCar, AnyOf<(&Looks, &Rig)>, &Motion, Option<&Realm>)>,
) {
    let now = now(&time);
    if now - server.sent < 1.0 / SEND_RATE {
        return;
    }
    server.sent = now;
    let map_due = now - server.map_sent >= 1.0 / MAP_RATE - 0.5 / SEND_RATE;
    if map_due {
        server.map_sent = now;
    }
    let map = server.map;
    let stamp = super::stamp(&time, &fixed);
    // Every car where it is now: a round's start or end, a rescue or a shop may have
    // moved one since `run_shadows`, and one sent where it was would go and come back
    // (a round's end: the others' cars far from the marker everyone is back at).
    for (mut peer, _) in &mut peers {
        peer.state = state_of(&peer, stamp);
    }
    if now - server.pings_sent >= 1.0 / PING_RATE {
        server.pings_sent = now;
        let pings: Vec<(PlayerId, u16)> = (peers.iter())
            .map(|(peer, _)| peer)
            .filter(|peer| peer.name.is_some())
            .filter_map(|peer| {
                let ms = peer.link.rtt()?.as_secs_f64() * 1000.0;
                Some((peer.id, ms.round().min(u16::MAX.into()) as u16))
            })
            .collect();
        let message = ToClient::Pings(pings);
        for (mut peer, _) in &mut peers {
            if peer.name.is_some() {
                peer.tell(&message);
            }
        }
    }
    // Where each player's car is, and in which world, for those watching them.
    let watched: HashMap<PlayerId, (Vec3, Realm)> = (peers.iter())
        .filter_map(|(peer, realm)| Some((peer.id, (peer.state?.position, Realm::of(realm)))))
        .collect();
    // The game clock: to a player just let in, and again every while.
    // With it what the trains look like (where they are is the clock's).
    // With it the weather: the world's, and that of the world they see (an event's round's
    // own, the watched player's), told again at once when that changes.
    let clock = ToClient::Clock(server.clock.reading(now));
    let train = ToClient::Train(crate::rail::TrainLooks::built_in());
    for (mut peer, realm) in &mut peers {
        if peer.name.is_none() || peer.bot.is_some() {
            continue;
        }
        let realm = match peer.following.and_then(|(p, _)| watched.get(&p)) {
            Some(&(_, realm)) => realm,
            None => Realm::of(realm),
        };
        let here = realms.in_realm(realm, server.weather);
        let due = now - peer.clock_told >= TELL_EVERY;
        if due || peer.weather_told != Some(here.source) {
            peer.weather_told = Some(here.source);
            let told = crate::weather::Told::of(server.weather, here, &server.clock, now);
            peer.tell(&ToClient::Weather(told));
        }
        if due {
            peer.clock_told = now;
            peer.tell(&clock);
            peer.tell(&train);
        }
    }

    // The cars there are to see: the players' heard from lately, with looks, and the
    // traffic, all on our clock. (Looks are copied only into the messages telling them.)
    enum Shown<'a> {
        Player(Arc<Looks>),
        Traffic(&'a Looks),
        /// A rig's (a lorry's) in their place.
        Rig(&'a Rig),
    }
    impl Shown<'_> {
        fn get(&self) -> Result<&Looks, &Rig> {
            match self {
                Shown::Player(looks) => Ok(looks),
                Shown::Traffic(looks) => Ok(looks),
                Shown::Rig(rig) => Err(rig),
            }
        }
    }
    struct Car<'a> {
        id: CarId,
        state: CarState,
        looks: Shown<'a>,
        /// Its state as the games read it (`CarState::as_sent`), worked out for the first
        /// player it's sent to.
        sent: OnceCell<Option<CarState>>,
        revision: u32,
        tag: Option<NameTag>,
        /// The colour a round mixes into its paint, if any.
        tint: Option<Rgba>,
        /// Whose it is, for the map.
        player: Option<PlayerId>,
        realm: Realm,
    }
    let players = peers
        .iter()
        .filter(|(peer, _)| now - peer.heard <= FROZEN)
        .filter_map(|(peer, realm)| {
            let state = peer.state?;
            let wake = state.wake && rounds.players_collide(Realm::of(realm));
            Some(Car {
                id: peer.car,
                state: CarState { wake, ..state },
                looks: Shown::Player(peer.looks.clone()?),
                sent: OnceCell::new(),
                revision: peer.revision,
                // In an event's round, everyone shows their name (an AI driver's marked).
                // (Coloured as the round says.)
                tag: (peer.name.as_ref())
                    .filter(|_| server.name_tags || realm.is_some_and(|r| *r != Realm::NORMAL))
                    .map(|name| NameTag {
                        name: crate::events::racing::marked(name, peer.bot.is_some()),
                        color: rounds.tag_color(peer.id),
                    }),
                tint: rounds.tint(peer.id),
                player: Some(peer.id),
                realm: Realm::of(realm),
            })
        });
    let traffic = traffic.iter().map(|(car, (looks, rig), motion, realm)| {
        let looks = match (looks, rig) {
            (Some(looks), _) => Shown::Traffic(looks),
            (None, Some(rig)) => Shown::Rig(rig),
            (None, None) => unreachable!("`AnyOf` has one"),
        };
        let body_offset = match looks.get() {
            Ok(looks) => looks.body_offset,
            Err(rig) => rig.body_offset,
        };
        let at = car.transform(body_offset);
        Car {
            id: car.id,
            state: CarState {
                time: stamp,
                position: at.translation,
                rotation: at.rotation,
                velocity: car.center_velocity(body_offset),
                angular_velocity: car.body.angular_velocity,
                motion: *motion,
                ghost: false,
                scripted: false,
                wake: true,
                heli: None,
                rocket: None,
            },
            looks,
            sent: OnceCell::new(),
            revision: 1,
            tag: None,
            tint: None,
            player: None,
            realm: Realm::of(realm),
        }
    });
    let cars: Vec<Car> = players.chain(traffic).collect();
    let cell = |p: Vec3| ((p.x / CELL).floor() as i32, (p.z / CELL).floor() as i32);
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, car) in cars.iter().enumerate() {
        grid.entry(cell(car.state.position)).or_default().push(i);
    }
    let reach = (NEAR / CELL).ceil() as i32;
    // How often something this far away is due, and when next.
    let due_after = |distance: f32| {
        let rate = RATES
            .iter()
            .find(|&&(within, _)| distance <= within)
            .map_or(RATES[RATES.len() - 1].1, |&(_, rate)| rate);
        // A little early, so a rate that's the send rate keeps up.
        now + 1.0 / rate - 0.5 / SEND_RATE
    };

    for (mut peer, realm) in &mut peers {
        let Some(own) = peer.state.filter(|_| peer.name.is_some()) else {
            continue;
        };
        // Around their car as we have it; their own too while we have it (the rescue
        // helicopter carrying it, or held while they watch another), which their game then
        // only shows. Watching another: around that one's car, in its world.
        let taken = peer.shadow.has_car();
        let (own_position, realm) = match peer.following.and_then(|(p, _)| watched.get(&p)) {
            Some(&(position, realm)) => (position, realm),
            None => (
                peer.shadow.interest().unwrap_or(own.position),
                Realm::of(realm),
            ),
        };
        // In an event's round, everyone in it is on the map.
        let map = if realm == Realm::NORMAL {
            map
        } else {
            MapPlayers::Everyone
        };
        let peer = &mut *peer;
        // The step of theirs these states are as of (see `drafting`).
        let step = peer.shadow.done();
        let (cx, cz) = cell(own_position);
        let mut states = Vec::new();
        let mut messages = Vec::new();
        let mut near = HashSet::new();
        // (Their own car while we have it wherever it is: a quick travel's rocket flies
        // it far from where their interest is.)
        let far_own = (taken.then(|| cars.iter().position(|car| car.id == peer.car)))
            .flatten()
            .filter(|&i| {
                let (x, z) = cell(cars[i].state.position);
                (x - cx).abs() > reach || (z - cz).abs() > reach
            });
        let cells = (cx - reach..=cx + reach)
            .flat_map(|x| (cz - reach..=cz + reach).map(move |z| (x, z)))
            .flat_map(|key| grid.get(&key).into_iter().flatten().copied());
        for i in cells.chain(far_own) {
            let car = &cars[i];
            let distance = car.state.position.distance(own_position);
            let ours = car.id == peer.car;
            if (ours && !taken) || car.realm != realm || (distance > NEAR && !ours) {
                continue;
            }
            near.insert(car.id);
            let told = peer.told.entry(car.id).or_insert(Told {
                revision: 0,
                tag: None,
                tint: None,
                due: 0.0,
            });
            if told.revision != car.revision {
                told.revision = car.revision;
                messages.push(match car.looks.get() {
                    Ok(looks) => {
                        let mut looks = Box::new(looks.clone());
                        looks.car.reduce_shapes();
                        ToClient::Looks { car: car.id, looks }
                    }
                    Err(rig) => ToClient::Rig {
                        car: car.id,
                        rig: Box::new(rig.clone()),
                    },
                });
            }
            let tag = if ours { None } else { car.tag.clone() };
            if told.tag != tag {
                told.tag.clone_from(&tag);
                messages.push(ToClient::Tag { car: car.id, tag });
            }
            // (Our own car's tint is told whether it's near or not, below.)
            if !ours && told.tint != car.tint {
                told.tint = car.tint;
                messages.push(ToClient::Tint {
                    car: car.id,
                    tint: car.tint,
                });
            }
            if now >= told.due {
                states.push((car.id, car.state));
                // (A rocket at the full rate however far: it moves too fast for fewer.)
                let full = ours || car.state.rocket.is_some();
                told.due = due_after(if full { 0.0 } else { distance });
                // What their game will have of it for their wakes.
                let hull = match car.looks.get() {
                    Ok(looks) => looks.hull,
                    Err(rig) => rig.hull,
                };
                if !ours
                    && peer.bot.is_none()
                    && let Some(sent) = car.sent.get_or_init(|| car.state.as_sent())
                {
                    peer.wakes.keep(step, car.id, sent, Some(hull));
                }
            }
        }
        // Our own car's tint, wherever it is.
        let tint = rounds.tint(peer.id);
        if peer.tint_told != tint {
            peer.tint_told = tint;
            messages.push(ToClient::Tint {
                car: peer.car,
                tint,
            });
        }
        // What's out of range (or gone) goes, and is told afresh when it's back.
        peer.told.retain(|&car, _| {
            let kept = near.contains(&car);
            if !kept {
                messages.push(ToClient::Gone { car });
            }
            kept
        });
        for message in &messages {
            peer.tell(message);
        }
        for message in ToClient::cars(step, &states) {
            peer.tell(&message);
        }
        peer.wakes.forget(step);

        if map_due {
            let shown: Vec<MapPlayer> = (cars.iter())
                .filter_map(|car| Some((car, car.player?, car.looks.get().ok()?)))
                .filter(|&(car, player, _)| player != peer.id && car.realm == realm)
                .filter(|(car, ..)| match map {
                    MapPlayers::Nobody => false,
                    MapPlayers::Near(within) => car.state.position.distance(own_position) <= within,
                    MapPlayers::Everyone => true,
                })
                .map(|(car, player, looks)| MapPlayer {
                    id: player,
                    position: car.state.position.xz(),
                    velocity: car.state.velocity.xz(),
                    forward: (car.state.rotation * Vec3::NEG_Z)
                        .xz()
                        .normalize_or(Vec2::NEG_Y),
                    paint: looks.build.paint,
                })
                .collect();
            for chunk in shown.chunks(MAP_PER_MESSAGE) {
                peer.tell(&ToClient::Map(chunk.to_vec()));
            }
        }
    }
}
