//! The server's side of the events: the rounds of car hunts, races, time trials and
//! heists, from the lobby at a marker to the end (see `hunt`, `race`, `heist`). Each running round has a realm
//! of its own: its players' entities get its `Realm` (so they see only each other and its
//! traffic), and the traffic has the round's density there (none without traffic).
//! A race's AI drivers (`race::Settings::ai`, set in the lobby) are spawned at its start
//! as players of their own (`Peer::bot`), on the grid after the players, and despawned
//! once it's over. A race set to one trim for everyone (`race::Settings::cars`) lends
//! the players a stock car of it at the start, as a hunt's "factory cars" are, and gives
//! them their own back once it's over for them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::prelude::*;

use super::ai::{self, Bot, Path};
use super::drag::{self, LANES, Strip, Timed, Timeslip};
use super::heist::{
    self, BUST_RANGE, BUST_SPEED, BUST_TIME, ESCAPE_RANGE, ESCAPE_SPEED, pick_escape,
};
use super::hunt::{self, CAUGHT_SPEED, CAUGHT_TIME, Catch, Ending};
use super::race::{self, BEST_KEPT, Best, COUNTDOWN, Course, FINISH_GRACE, MAX_RACERS, Racer};
use super::round::{Action, Game, Outcome, Phase, Play, Round};
use super::{Event, EventKind, marker_spot, start_spot};
use crate::car::{CarSetup, ResetRule, heading};
use crate::catalogue::Current;
use crate::heli::{CHASE_HEIGHT, Chase, HeliPose};
use crate::net::protocol::{CarState, PlayerId, SERVER, ToClient};
use crate::net::server::{Peer, Server};
use crate::net::shadow::{BakedMaps, Shadow, Spot};
use crate::physics::engine::hardware::EngineHardware;
use crate::shops::ShopKind;
use crate::spec::CarSpec;
use crate::terrain::Terrain;
use crate::traffic::network::Network;
use crate::traffic::{CarNumbers, Realm, Traffic, TrafficCar, Wanted};

/// How often the hunt's helicopter (a heist's escort) is sent to the players in the round
/// (per second).
const HELI_RATE: f64 = 15.0;
/// A robber's car the escort never took (it couldn't: put at the garage park at once
/// instead) counts as set down this long after they got to the escape point (s).
const ESCORT_GRACE: f64 = 1.0;

/// A player asks to enter only this near the event's marker (m): stopped on it, as their
/// game sees it, give or take what their state is behind.
const ENTER_RANGE: f32 = 15.0;

/// A player asked something of the events.
#[derive(Message, Clone, Debug)]
pub struct EventAction {
    pub player: PlayerId,
    pub action: Action,
}

/// The best times' lists: per event, route and traffic.
type BestKey = (u16, u8, bool);

/// Every round there is, lobbies and running ones.
#[derive(Resource, Default)]
pub struct Rounds {
    list: Vec<Live>,
    /// The last realm given to a round.
    realm: u32,
    /// Who's in which event, as everyone was last told, and who was told.
    busy: Vec<(PlayerId, u16)>,
    told_busy: HashSet<PlayerId>,
    /// The players given a round's realm (only theirs are taken away again).
    in_realms: HashSet<PlayerId>,
    /// The time trials' best times, this session.
    best: HashMap<BestKey, Vec<Best>>,
    /// Each player in a running round: its event, when it started and their slot in it
    /// (their car was put on its start spot then).
    started: HashMap<PlayerId, (u16, f64, usize)>,
    /// When each player (by name) last robbed a bank (the server's clock, s), for the
    /// cooldown; this session only.
    robbed: HashMap<String, f64>,
    /// The cars AI drivers drive and races lend players, by their trim (its place in the
    /// catalogue): what they're built of, their engine's hardware and its fingerprint; and
    /// the fingerprints whose maps the server has.
    trims: HashMap<u16, Trim>,
    ready: HashSet<u64>,
}

/// A trim's stock car: what it's built of, its engine's hardware and its fingerprint.
type Trim = (CarSpec, EngineHardware, u64);

/// The car of the catalogue's trim `trim`, worked out once.
fn trim_car<'a>(
    trims: &'a mut HashMap<u16, Trim>,
    catalogue: &crate::catalogue::Shared,
    trim: u16,
) -> Option<&'a Trim> {
    use std::collections::hash_map::Entry;
    match trims.entry(trim) {
        Entry::Occupied(known) => Some(known.into_mut()),
        Entry::Vacant(new) => {
            let made = catalogue.trims.get(usize::from(trim))?;
            let spec = CarSpec::of(&CarSetup::of_trim(catalogue, &made.id)?);
            let hardware = spec.parts.hardware();
            let print = crate::physics::engine::maps::fingerprint(&hardware);
            Some(new.insert((spec, hardware, print)))
        }
    }
}

/// Spawns an AI driver called `name`, a player of its own (`Peer::bot`) in `spec`'s car
/// driven by `bot`; its player id.
fn spawn_bot(
    commands: &mut Commands,
    server: &Server,
    (numbers, baked): (&mut CarNumbers, &mut BakedMaps),
    spec: &CarSpec,
    name: String,
    bot: Bot,
) -> PlayerId {
    let mut shadow = Shadow::direct();
    shadow.set_spec(spec.clone(), baked);
    let id = server.next_player();
    commands.spawn(Peer::bot(id, numbers.take(), name, shadow, bot));
    id
}

/// The AI drivers' racing line of every route of the server's events, by event and
/// route: built once the events are on the map (at the server's start, again when they're
/// put there anew), with room for the catalogue's widest car, so a race's start doesn't
/// wait for it.
#[derive(Resource, Default)]
pub struct Lines {
    /// The `Server::events_version` they were built for.
    version: Option<u32>,
    paths: HashMap<(u16, u8), Arc<Path>>,
}

impl Lines {
    /// The racing line of `event`'s `route` (their places in the server's lists).
    pub fn get(&self, event: u16, route: u8) -> Option<&Arc<Path>> {
        self.paths.get(&(event, route))
    }
}

/// Builds the racing lines (`Lines`) of the server's events if they aren't yet.
pub fn build_lines(
    mut lines: ResMut<Lines>,
    server: Res<Server>,
    terrain: Res<Terrain>,
    catalogue: Res<Current>,
) {
    let version = server.events_version();
    if lines.version == Some(version) {
        return;
    }
    let started = bevy::platform::time::Instant::now();
    let half_width = ai::widest(&catalogue.0);
    lines.paths = (server.events().iter().enumerate())
        .flat_map(|(e, event)| {
            let terrain = &terrain;
            (event.routes.iter().enumerate()).map(move |(r, route)| {
                let course = Course::new(route, 1);
                let path = Path::new(&course, terrain, half_width);
                ((e as u16, r as u8), Arc::new(path))
            })
        })
        .collect();
    lines.version = Some(version);
    if !lines.paths.is_empty() {
        info!(
            "The AI's racing lines of {} routes built in {:.0} ms",
            lines.paths.len(),
            started.elapsed().as_secs_f64() * 1e3
        );
    }
}

/// The AI drivers racing in `list`'s rounds but the one at `except` (those set in a lobby
/// count only once it starts: a lobby nobody starts keeps none from the others).
fn ai_in_use(list: &[Live], except: Option<usize>) -> usize {
    (list.iter().enumerate())
        .filter(|&(i, live)| Some(i) != except && live.round.running())
        .map(|(_, live)| live.bots.len())
        .sum()
}

/// From when on the player called `name` may rob a bank again (`Settings::ready`).
fn ready(robbed: &HashMap<String, f64>, name: &str) -> u32 {
    robbed
        .get(name)
        .map_or(0, |&at| (at + heist::COOLDOWN).ceil() as u32)
}

impl Rounds {
    /// Whether players' cars collide in `realm` (not in a race set so they don't).
    pub fn players_collide(&self, realm: Realm) -> bool {
        (self.list.iter())
            .filter(|live| live.realm == realm && realm != Realm::NORMAL)
            .all(|live| live.round.game.race().is_none_or(|race| race.collisions))
    }

    /// The rounds there are.
    pub fn iter(&self) -> impl Iterator<Item = &Round> {
        self.list.iter().map(|live| &live.round)
    }
}

/// A round on the server.
struct Live {
    round: Round,
    /// Its realm while it runs.
    realm: Realm,
    /// What the host (in a hunt, the hunted) is called (kept for the outcome should they
    /// leave).
    host_name: String,
    /// Its players need telling how it stands.
    changed: bool,
    /// The helicopter over the hunted while a hunt runs (over the escape point while a
    /// heist does), and when it was last sent (s).
    heli: Option<Chase>,
    heli_sent: f64,
    /// A hot heist's police helicopter over the robber (heat 4 on, from when the police
    /// come), and when it was last sent (s).
    police_heli: Option<Chase>,
    police_heli_sent: f64,
    /// A race's course while it runs, and where each racer's car was last seen (map x, z).
    course: Option<Course>,
    seen: HashMap<PlayerId, Vec2>,
    /// A heist's escort carrying the robber away, once they got to the escape point.
    escort: Option<Escort>,
    /// Lines for everyone's chat (in every world): how a heist ended.
    news: Vec<String>,
    /// A race's AI drivers while it runs (players of their own, after the others); a drag
    /// race's AI opponent.
    bots: Vec<PlayerId>,
    /// A drag race's strip while it runs.
    strip: Option<Arc<Strip>>,
}

/// Where a heist's escort takes the robber's car (map x, z, and the yaw it's set down
/// facing), and where it hovers when it comes down for it (and its yaw).
type EscortCall = ((Vec2, f32), (Vec3, f32));

/// A heist's getaway: the escort carries the car to the garage park.
struct Escort {
    /// The garage park (its place in the server's shops).
    garage: u16,
    /// When the robber got there (s, the server's clock), and whether the server has had
    /// the car since.
    since: f64,
    taken: bool,
}

impl Live {
    fn new(event: u16, player: PlayerId, game: Game, name: String) -> Self {
        Self {
            round: Round {
                event,
                players: vec![player],
                host: player,
                game,
                phase: Phase::Lobby { last: None },
                best: Vec::new(),
                ai_room: 0,
                preparing: false,
            },
            realm: Realm::NORMAL,
            host_name: name,
            changed: true,
            heli: None,
            heli_sent: f64::NEG_INFINITY,
            police_heli: None,
            police_heli_sent: f64::NEG_INFINITY,
            course: None,
            seen: HashMap::new(),
            escort: None,
            news: Vec::new(),
            bots: Vec::new(),
            strip: None,
        }
    }

    fn has(&self, player: PlayerId) -> bool {
        self.round.players.contains(&player)
    }

    /// Whether others can join it in its lobby (a time trial and a heist are private).
    fn open(&self) -> bool {
        !matches!(self.round.game, Game::Trial(_) | Game::Heist(_))
    }

    /// The best times' list it shows.
    fn best_key(&self) -> Option<BestKey> {
        let settings = self.round.game.race()?;
        Some((self.round.event, settings.route, settings.traffic))
    }
}

/// Takes in what players asked, lets go of the ones who left, runs the rounds under way,
/// and tells everyone in a round how it stands.
#[allow(clippy::too_many_arguments)]
pub fn run_rounds(
    mut commands: Commands,
    mut rounds: ResMut<Rounds>,
    server: Res<Server>,
    mut traffic: ResMut<Traffic>,
    (mut numbers, mut baked): (ResMut<CarNumbers>, ResMut<BakedMaps>),
    (time, fixed, terrain): (Res<Time<Real>>, Res<Time<Fixed>>, Res<Terrain>),
    (network, catalogue, lines): (Option<Res<Network>>, Res<Current>, Res<Lines>),
    mut actions: MessageReader<EventAction>,
    mut contacts: ResMut<crate::net::server::Contacts>,
    mut peers: Query<(Entity, &mut Peer, Option<&Realm>)>,
    police: Query<(&TrafficCar, &Realm)>,
) {
    let now = time.elapsed_secs_f64();
    let rounds = &mut *rounds;
    let events = server.events();
    let present: HashMap<PlayerId, (String, Option<Vec3>, Option<f32>)> = (peers.iter())
        .filter_map(|(_, peer, _)| {
            let state = peer.state;
            Some((
                peer.id,
                (
                    peer.name.clone()?,
                    state.map(|s| s.position),
                    state.map(|s| s.velocity.length()),
                ),
            ))
        })
        .collect();
    // The drag racers' slips, as the cars' steps timed them.
    let slips: HashMap<PlayerId, drag::Slip> = (peers.iter())
        .filter_map(|(_, peer, _)| Some((peer.id, peer.timed.as_ref()?.clock.slip)))
        .collect();
    let name = |player: PlayerId| {
        present
            .get(&player)
            .map(|p| p.0.clone())
            .unwrap_or_default()
    };
    let entities: HashMap<PlayerId, Entity> = (peers.iter())
        .map(|(entity, peer, _)| (peer.id, entity))
        .collect();
    // The most AI drivers there may be, and the trim a new one drives.
    let ai_cars = server.ai_cars();
    let start_trim = ai::start_trim(&catalogue);
    // Who's out of their round now, to be told.
    let mut out = Vec::new();
    // Who's paid what (cents): robbers who got away.
    let mut prizes: HashMap<PlayerId, i64> = HashMap::new();
    // Robbers the escort comes for now: where to, and where it hovers.
    let mut escorts: HashMap<PlayerId, EscortCall> = HashMap::new();
    // Robbers set down at the garage park, to go in there (the shop, what to say).
    let mut into_shop: HashMap<PlayerId, (u16, String)> = HashMap::new();
    // Robbers busted (or who gave up): their cars impounded, they're put in the garage
    // park's hall without one (what to say there).
    let mut busted: HashMap<PlayerId, String> = HashMap::new();
    // (Without a garage park nothing's impounded: a busted robber is back at the bank.)
    let impounds = (server.shops().iter()).any(|shop| shop.kind == ShopKind::Garage);
    // Where the police on duty are, by realm (map x, z).
    let mut on_duty: HashMap<Realm, Vec<Vec2>> = HashMap::new();
    for (car, realm) in &police {
        if car.police && !car.crashed {
            on_duty
                .entry(*realm)
                .or_default()
                .push(car.body.position.xz());
        }
    }
    // Whose car the server has (a rescue or an escort carrying it).
    let taken: HashSet<PlayerId> = (peers.iter())
        .filter(|(_, peer, _)| peer.shadow.taken())
        .map(|(_, peer, _)| peer.id)
        .collect();

    // The ones gone from the server leave their rounds (a robber's car was impounded as
    // they went).
    for live in &mut rounds.list {
        for player in live.round.players.clone() {
            if !present.contains_key(&player) {
                leave(live, player, &name, events, now);
            }
        }
    }
    for EventAction { player, action } in actions.read().cloned() {
        let mine = rounds.list.iter().position(|live| live.has(player));
        // The event at `event`, if the player's car is at its marker.
        let near = |event: u16| {
            (events.get(usize::from(event)))
                .zip(present.get(&player).and_then(|p| p.1))
                .filter(|(event, at)| event.at.distance(at.xz()) < ENTER_RANGE)
                .map(|(event, _)| event)
        };
        match action {
            Action::Enter(event) => {
                let Some(kind) = near(event).map(|e| e.kind) else {
                    continue;
                };
                // The most racers the lobby's route has grid spots for.
                let room = |live: &Live| {
                    let route = (live.round.game.race())
                        .and_then(|settings| route_of(events, live.round.event, settings));
                    route.map_or(MAX_RACERS, |route| route.spots())
                };
                if mine.is_some() {
                    continue;
                }
                let ready = ready(&rounds.robbed, &name(player));
                // (A drag strip's lobby is for two: the next ones in get another.)
                let lobby = (rounds.list.iter_mut()).find(|live| {
                    live.round.event == event
                        && !live.round.running()
                        && live.open()
                        && (kind != EventKind::Drag || live.round.players.len() < LANES)
                });
                match lobby {
                    Some(live)
                        if kind == EventKind::Hunt || live.round.players.len() < room(live) =>
                    {
                        live.round.players.push(player);
                        // A second player takes a drag race's AI opponent's place.
                        if let Game::Drag(settings) = &mut live.round.game {
                            settings.ai = None;
                        }
                        live.changed = true;
                    }
                    Some(_) => {}
                    None => {
                        let game = match kind {
                            EventKind::Hunt => Game::Hunt(default()),
                            EventKind::Race => Game::Race(default()),
                            EventKind::Heist => Game::Heist(heist::Settings { ready, ..default() }),
                            EventKind::Drag => Game::Drag(default()),
                        };
                        rounds
                            .list
                            .push(Live::new(event, player, game, name(player)));
                    }
                }
            }
            Action::Trial(event) => {
                if mine.is_none() && near(event).is_some_and(|e| e.kind == EventKind::Race) {
                    let game = Game::Trial(default());
                    rounds
                        .list
                        .push(Live::new(event, player, game, name(player)));
                }
            }
            Action::Leave => {
                // (Not while the escort carries a robber away: they got away.)
                if let Some(i) = mine.filter(|&i| rounds.list[i].escort.is_none()) {
                    let live = &mut rounds.list[i];
                    // Giving up a heist under way is a bust.
                    let robbing = live.round.running() && live.round.heist().is_some();
                    leave(live, player, &name, events, now);
                    if robbing {
                        let said = (live.round.last()).map_or_else(String::new, Outcome::text);
                        busted.insert(player, said);
                        if impounds {
                            rounds.started.remove(&player);
                        }
                    }
                    out.push(player);
                }
            }
            Action::Game(game) => {
                let elsewhere = ai_in_use(&rounds.list, mine);
                if let Some(live) = mine.map(|i| &mut rounds.list[i])
                    && live.round.host == player
                    && !live.round.running()
                    && let Some(game) = live.round.game.with(&game)
                {
                    let routes = (events.get(usize::from(live.round.event)))
                        .map_or(0, |event| event.routes.len());
                    let humans = live.round.players.len();
                    live.round.game = match game {
                        Game::Hunt(settings) => Game::Hunt(settings.clamped()),
                        Game::Race(settings) => {
                            // AI drivers on the grid's spots the players leave, as many as
                            // the server takes.
                            let mut settings = settings.clamped(routes);
                            let spots = route_of(events, live.round.event, &settings)
                                .map_or(0, race::Route::spots);
                            let most = (spots.saturating_sub(humans))
                                .min(ai_cars.saturating_sub(elsewhere));
                            settings.clamp_ai(most, catalogue.trims.len(), start_trim);
                            Game::Race(settings)
                        }
                        Game::Trial(settings) => Game::Trial(race::Settings {
                            ai: Vec::new(),
                            cars: race::Cars::Own,
                            ..settings.clamped(routes)
                        }),
                        // An AI opponent only while the host is alone, if the server
                        // takes one.
                        Game::Drag(settings) => Game::Drag(settings.clamped(
                            catalogue.trims.len(),
                            start_trim,
                            humans == 1 && ai_cars > elsewhere,
                        )),
                        // (When they may rob again is the server's.)
                        Game::Heist(settings) => Game::Heist(heist::Settings {
                            ready: live.round.heist().map_or(0, |s| s.ready),
                            ..settings.clamped()
                        }),
                    };
                    live.changed = true;
                }
            }
            Action::Host(other) => {
                if let Some(live) = mine.map(|i| &mut rounds.list[i])
                    && live.round.host == player
                    && !live.round.running()
                    && live.has(other)
                {
                    live.round.host = other;
                    live.host_name = name(other);
                    live.changed = true;
                }
            }
            Action::Start => {
                let elsewhere = ai_in_use(&rounds.list, mine);
                let Some(live) = mine.map(|i| &mut rounds.list[i]) else {
                    continue;
                };
                // (A drag race can be run alone.)
                let fewest = match live.round.game {
                    Game::Trial(_) | Game::Heist(_) | Game::Drag(_) => 1,
                    Game::Hunt(_) | Game::Race(_) => 2,
                };
                // A race's AI drivers count, within the server's limit; the cars (theirs
                // and any lent to the players) must be ready.
                let ai = match &live.round.game {
                    Game::Race(settings) => settings.ai.len(),
                    Game::Drag(settings) => usize::from(settings.ai.is_some()),
                    _ => 0,
                };
                if live.round.host != player
                    || live.round.running()
                    || live.round.players.len() + ai < fewest
                    || live.round.preparing
                    || (ai > 0 && elsewhere + ai > ai_cars)
                {
                    continue;
                }
                // A bank robbed lately: not again yet.
                if (live.round.heist()).is_some_and(|settings| settings.wait(now) > 0.0) {
                    continue;
                }
                let event = events.get(usize::from(live.round.event));
                let play = match &live.round.game {
                    Game::Hunt(_) => Play::Hunt { slow: None },
                    Game::Heist(settings) => {
                        let Some(event) = event else {
                            continue;
                        };
                        let roll = now.to_bits() ^ u64::from(player).rotate_left(32);
                        let roll = roll.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32;
                        let Some(escape) =
                            pick_escape(&event.escapes, event.at, settings.heat(), roll)
                        else {
                            continue;
                        };
                        Play::Heist {
                            escape,
                            escorted: false,
                            cornered: None,
                        }
                    }
                    Game::Drag(settings) => {
                        let Some(strip) = event.and_then(|event| event.strip.clone()) else {
                            continue;
                        };
                        if live.round.players.len() + ai > LANES {
                            continue;
                        }
                        let strip = Arc::new(strip);
                        let green = drag::green(now);
                        // The AI opponent, a player of its own in the other lane, in its
                        // trim's stock car.
                        let mut bots = Vec::new();
                        if let Some(driver) = settings.ai
                            && let Some((spec, ..)) =
                                trim_car(&mut rounds.trims, &catalogue.0, driver.trim)
                        {
                            let lane = live.round.players.len();
                            let seed = now.to_bits() ^ u64::from(live.round.event).rotate_left(48);
                            let bot =
                                Bot::dragster(strip.clone(), lane, green, settings.ai_skill, seed);
                            let name = ai::name(0);
                            let id = spawn_bot(
                                &mut commands,
                                &server,
                                (&mut numbers, &mut baked),
                                spec,
                                name.clone(),
                                bot,
                            );
                            bots.push((id, name));
                        }
                        live.round.players.extend(bots.iter().map(|(id, _)| *id));
                        live.bots = bots.iter().map(|(id, _)| *id).collect();
                        live.strip = Some(strip);
                        let lanes = (live.round.players.iter())
                            .map(|&player| {
                                let bot = bots.iter().find(|(id, _)| *id == player);
                                drag::Lane {
                                    player,
                                    name: bot
                                        .map_or_else(|| name(player), |(_, name)| name.clone()),
                                    ai: bot.is_some(),
                                    left: false,
                                    slip: default(),
                                }
                            })
                            .collect();
                        Play::Drag(drag::Run {
                            green,
                            lanes,
                            closes: green + drag::LONGEST,
                        })
                    }
                    Game::Race(settings) | Game::Trial(settings) => {
                        let Some(route) =
                            event.and_then(|event| event.routes.get(usize::from(settings.route)))
                        else {
                            continue;
                        };
                        if live.round.players.len() + ai > route.spots() {
                            continue;
                        }
                        let course = Course::new(route, settings.laps);
                        // The AI drivers, players of their own after the others, in their
                        // trims' stock cars.
                        let mut bots = Vec::new();
                        if ai > 0 {
                            let line = lines.get(live.round.event, settings.route).cloned();
                            let path = line.unwrap_or_else(|| {
                                // (Never so: `build_lines` runs first.)
                                let half_width = ai::widest(&catalogue.0);
                                Arc::new(Path::new(&course, &terrain, half_width))
                            });
                            let round = now.to_bits() ^ u64::from(live.round.event).rotate_left(48);
                            for (slot, driver) in settings.ai.iter().enumerate() {
                                let Some((spec, ..)) =
                                    trim_car(&mut rounds.trims, &catalogue.0, driver.trim)
                                else {
                                    continue;
                                };
                                let (skill, reaction) = ai::skill(settings.ai_skill, round, slot);
                                let bot = Bot::new(path.clone(), skill, reaction);
                                let name = ai::name(slot);
                                let id = spawn_bot(
                                    &mut commands,
                                    &server,
                                    (&mut numbers, &mut baked),
                                    spec,
                                    name.clone(),
                                    bot,
                                );
                                bots.push((id, name));
                            }
                        }
                        live.round.players.extend(bots.iter().map(|(id, _)| *id));
                        live.bots = bots.iter().map(|(id, _)| *id).collect();
                        live.course = Some(course);
                        live.seen.clear();
                        let name = |player| match bots.iter().find(|(id, _)| *id == player) {
                            Some((_, name)) => name.clone(),
                            None => name(player),
                        };
                        Play::Race(standing(&live.round.players, &live.bots, &name, now))
                    }
                };
                rounds.realm += 1;
                live.realm = Realm(rounds.realm);
                let traffic_on = match &live.round.game {
                    Game::Hunt(settings) => settings.traffic,
                    Game::Race(settings) | Game::Trial(settings) => settings.traffic,
                    Game::Heist(_) => true,
                    // (Nothing else on the strip.)
                    Game::Drag(_) => false,
                };
                let cars = if traffic_on { traffic.cars } else { 0 };
                traffic.realms.insert(live.realm, cars);
                live.round.phase = Phase::Running { start: now, play };
                if let Game::Heist(settings) = &live.round.game {
                    let escape = live.round.escape(events);
                    let force = heist::force(settings.heat(), escape);
                    traffic.police.insert(live.realm, force);
                    // Robbed: not again until the cooldown's over.
                    rounds.robbed.insert(name(player), now);
                    let ready = ready(&rounds.robbed, &name(player));
                    live.round.game = Game::Heist(heist::Settings { ready, ..*settings });
                }
                live.changed = true;
                info!(
                    "A {} started in realm {} with {} players ({} AI drivers)",
                    live.round.game.title().to_lowercase(),
                    live.realm.0,
                    live.round.players.len(),
                    live.bots.len()
                );
            }
            Action::Restart => {
                if let Some(live) = mine.map(|i| &mut rounds.list[i])
                    && matches!(live.round.game, Game::Trial(_))
                    && live.round.running()
                {
                    live.seen.clear();
                    live.round.phase = Phase::Running {
                        start: now,
                        play: Play::Race(standing(&live.round.players, &[], &name, now)),
                    };
                    live.changed = true;
                }
            }
        }
    }

    // Tagged: a hunter's car touched the hunted's on the server.
    for (a, b) in std::mem::take(&mut contacts.0) {
        let Some(live) = (rounds.list.iter_mut()).find(|live| live.has(a) && live.has(b)) else {
            continue;
        };
        let (Phase::Running { start, .. }, Some(&settings)) =
            (&live.round.phase, live.round.hunt())
        else {
            continue;
        };
        let hunted = live.round.host;
        let hunter = match () {
            _ if a == hunted => b,
            _ if b == hunted => a,
            _ => continue,
        };
        let hunting = *start + f64::from(settings.head_start);
        if settings.catch == Catch::Tag && now >= hunting {
            let by = name(hunter);
            end_hunt(
                live,
                Ending::Tagged {
                    by,
                    after: (now - hunting) as f32,
                },
            );
        }
    }
    // The hunts under way: is the hunted caught, or is the time up?
    for live in &mut rounds.list {
        let Game::Hunt(settings) = live.round.game else {
            continue;
        };
        let Phase::Running {
            start,
            play: Play::Hunt { slow },
        } = &mut live.round.phase
        else {
            continue;
        };
        let hunting = *start + f64::from(settings.head_start);
        if now >= hunting + f64::from(settings.duration) {
            end_hunt(live, Ending::Escaped);
            continue;
        }
        let speed = present.get(&live.round.host).and_then(|p| p.2);
        let Some(speed) = speed.filter(|_| now >= hunting) else {
            continue;
        };
        if speed >= CAUGHT_SPEED {
            live.changed |= slow.take().is_some();
        } else if let Some(since) = *slow {
            if now - since >= CAUGHT_TIME {
                end_hunt(live, Ending::Caught((now - hunting) as f32));
            }
        } else {
            *slow = Some(now);
            live.changed = true;
        }
    }
    // The heists under way: stopped at the escape point, the escort carries the robber
    // to the garage park, and they got away with the loot once set down there (without a
    // garage park, at once).
    for live in &mut rounds.list {
        let (Game::Heist(settings), Some(escape)) =
            (live.round.game.clone(), live.round.escape(events))
        else {
            continue;
        };
        let Phase::Running { start, play } = &mut live.round.phase else {
            continue;
        };
        let (start, robber) = (*start, live.round.host);
        let loot = i64::from(settings.loot) * 100;
        if let Some(escort) = &mut live.escort {
            // (Timed to the escape point, not the garage park.)
            let ending = heist::Ending::Escaped((escort.since - start) as f32);
            let carried = taken.contains(&robber);
            escort.taken |= carried;
            // Set down (or never taken: put there at once, see below).
            let down = !carried && (escort.taken || now - escort.since > ESCORT_GRACE);
            if down {
                let garage = escort.garage;
                live.escort = None;
                prizes.insert(robber, loot);
                end_heist(live, ending);
                let said = (live.round.last()).map_or_else(String::new, Outcome::text);
                into_shop.insert(robber, (garage, said));
                // Out of the round, where they are (not back to the bank).
                live.round.players.retain(|&p| p != robber);
                live.seen.remove(&robber);
                rounds.started.remove(&robber);
                out.push(robber);
            }
            continue;
        }
        let Some((_, Some(at), Some(speed))) = present.get(&robber) else {
            continue;
        };
        // Slow with the police near: cornered, and busted if it lasts.
        let police_near = (on_duty.get(&live.realm).into_iter().flatten())
            .any(|p| p.distance(at.xz()) < BUST_RANGE);
        let cornered = (*speed < BUST_SPEED && police_near).then_some(now);
        if let Play::Heist {
            cornered: since, ..
        } = play
        {
            match (*since, cornered) {
                (Some(since), Some(_)) if now - since >= BUST_TIME => {
                    let after = (now - start) as f32;
                    end_heist(
                        live,
                        heist::Ending::Busted {
                            after,
                            gave_up: false,
                        },
                    );
                    let said = (live.round.last()).map_or_else(String::new, Outcome::text);
                    busted.insert(robber, said);
                    if impounds {
                        // Out of the round where they are (not back to the bank).
                        live.round.players.retain(|&p| p != robber);
                        live.seen.remove(&robber);
                        rounds.started.remove(&robber);
                        out.push(robber);
                    }
                    continue;
                }
                (Some(_), Some(_)) | (None, None) => {}
                _ => {
                    *since = cornered;
                    live.changed = true;
                }
            }
        }
        if at.xz().distance(escape) >= ESCAPE_RANGE || *speed >= ESCAPE_SPEED {
            continue;
        }
        let garage = (server.shops().iter().enumerate())
            .filter(|(_, shop)| shop.kind == ShopKind::Garage)
            .min_by(|(_, a), (_, b)| a.at.distance(escape).total_cmp(&b.at.distance(escape)));
        let Some((garage, shop)) = garage else {
            prizes.insert(robber, loot);
            end_heist(live, heist::Ending::Escaped((now - start) as f32));
            continue;
        };
        let from = live.heli.map_or_else(
            || (*at + Vec3::Y * CHASE_HEIGHT, 0.0),
            |heli| (heli.position, heli.yaw),
        );
        let to = crate::shops::kerb(&terrain, shop.at);
        escorts.insert(robber, (to, from));
        live.escort = Some(Escort {
            garage: garage as u16,
            since: now,
            taken: false,
        });
        live.heli = None;
        if let Play::Heist { escorted, .. } = play {
            *escorted = true;
        }
        live.changed = true;
    }
    // The races under way: who went through their next gate, who's through, is it over?
    let mut new_best: Vec<(BestKey, Best)> = Vec::new();
    for live in &mut rounds.list {
        let positions: Vec<(PlayerId, Vec2)> = (live.round.players.iter())
            .filter_map(|&p| Some((p, present.get(&p)?.1?.xz())))
            .collect();
        let key = live.best_key();
        let Phase::Running {
            start,
            play: Play::Race(standing),
        } = &mut live.round.phase
        else {
            continue;
        };
        let Some(course) = &live.course else {
            continue;
        };
        let go = *start + COUNTDOWN;
        for (player, at) in positions {
            let before = live.seen.insert(player, at);
            let Some(racer) = (standing.racers.iter_mut()).find(|r| r.player == player) else {
                continue;
            };
            let Some(before) = before.filter(|_| now >= go && racer.finished.is_none()) else {
                continue;
            };
            let passed = usize::from(racer.gates);
            if !course.next(passed).crossed(before, at) {
                continue;
            }
            racer.gates += 1;
            racer.at = now;
            live.changed = true;
            if course.ends_lap(passed + 1) {
                let lap = (now - go) as f32 - racer.laps.iter().sum::<f32>();
                racer.laps.push(lap);
                if let Some(key) = key.filter(|_| matches!(live.round.game, Game::Trial(_))) {
                    new_best.push((
                        key,
                        Best {
                            name: racer.name.clone(),
                            time: lap,
                        },
                    ));
                }
            }
            if passed + 1 >= course.total() {
                racer.finished = Some((now - go) as f32);
                standing.closes.get_or_insert(now + FINISH_GRACE);
            }
        }
        let over = (standing.racers.iter()).all(|r| r.finished.is_some() || r.left)
            || standing.closes.is_some_and(|closes| now >= closes);
        if over {
            end_race(live, events);
        }
    }
    // The drag races under way: each lane's slip as its car's steps timed it; over once
    // everyone has braked past the line (or when it closes).
    for live in &mut rounds.list {
        let Phase::Running {
            play: Play::Drag(run),
            ..
        } = &mut live.round.phase
        else {
            continue;
        };
        for lane in &mut run.lanes {
            if let Some(&slip) = slips.get(&lane.player).filter(|slip| **slip != lane.slip) {
                lane.slip = slip;
                live.changed = true;
            }
        }
        let racing = || run.lanes.iter().filter(|lane| !lane.left);
        let closes = if racing().all(|lane| lane.slip.elapsed().is_some()) {
            now + drag::SHUTDOWN_TIME
        } else if racing().any(|lane| lane.slip.elapsed().is_some()) {
            now + drag::FINISH_GRACE
        } else {
            run.closes
        };
        if closes < run.closes {
            run.closes = closes;
            live.changed = true;
        }
        if now >= run.closes {
            end_drag(live);
        }
    }
    // The AI drivers of races over go.
    for live in &mut rounds.list {
        if live.round.running() || live.bots.is_empty() {
            continue;
        }
        let bots = std::mem::take(&mut live.bots);
        live.round.players.retain(|p| !bots.contains(p));
        for bot in bots {
            live.seen.remove(&bot);
            rounds.started.remove(&bot);
            if let Some(&entity) = entities.get(&bot) {
                commands.entity(entity).despawn();
            }
        }
        live.changed = true;
    }
    // Each lobby's AI drivers: no more than the grid's spots the players leave, their
    // cars' engines' maps baked before it can start, and how many the server takes for it
    // now (its limit less those racing elsewhere: a lobby with more can't start).
    for i in 0..rounds.list.len() {
        let elsewhere = ai_in_use(&rounds.list, Some(i));
        let live = &mut rounds.list[i];
        let humans = live.round.players.len();
        let spots = (live.round.game.race())
            .and_then(|settings| route_of(events, live.round.event, settings))
            .map_or(0, race::Route::spots);
        if live.round.running() {
            continue;
        }
        // The trims its AI drivers drive, and the one lent to its players.
        let (drivers, cars): (Vec<u16>, race::Cars) = match &mut live.round.game {
            Game::Race(settings) => {
                if settings.ai.len() + humans > spots {
                    settings.ai.truncate(spots.saturating_sub(humans));
                    live.changed = true;
                }
                (
                    settings.ai.iter().map(|driver| driver.trim).collect(),
                    settings.cars,
                )
            }
            Game::Drag(settings) => {
                if humans > 1 && settings.ai.take().is_some() {
                    live.changed = true;
                }
                (
                    settings.ai.iter().map(|driver| driver.trim).collect(),
                    settings.cars,
                )
            }
            _ => continue,
        };
        let mut preparing = false;
        let lent = match cars {
            race::Cars::Trim(trim) => Some(trim),
            race::Cars::Own => None,
        };
        for trim in drivers.into_iter().chain(lent) {
            let Some((_, hardware, print)) = trim_car(&mut rounds.trims, &catalogue.0, trim) else {
                continue;
            };
            if !rounds.ready.contains(print) {
                if baked.ready(*print, hardware) {
                    rounds.ready.insert(*print);
                } else {
                    preparing = true;
                }
            }
        }
        let room = ai_cars.saturating_sub(elsewhere).min(255) as u8;
        if (preparing, room) != (live.round.preparing, live.round.ai_room) {
            (live.round.preparing, live.round.ai_room) = (preparing, room);
            live.changed = true;
        }
    }
    // A loop's laps and a sprint's whole way go on the list of best times.
    for (key, best) in new_best {
        let list = rounds.best.entry(key).or_default();
        match list.iter_mut().find(|b| b.name == best.name) {
            Some(theirs) if theirs.time <= best.time => continue,
            Some(theirs) => theirs.time = best.time,
            None => list.push(best),
        }
        list.sort_by(|a, b| a.time.total_cmp(&b.time));
        list.truncate(BEST_KEPT);
        for live in &mut rounds.list {
            if live.best_key() == Some(key) {
                live.changed = true;
            }
        }
    }
    // The helicopter over the hunted in every hunt under way, sent to its players wherever
    // they are.
    let dt = time.delta_secs();
    let stamp = crate::net::stamp(&time, &fixed);
    let hunted_states: HashMap<PlayerId, CarState> = (peers.iter())
        .filter_map(|(_, peer, _)| Some((peer.id, peer.state?)))
        .collect();
    let mut helis: HashMap<PlayerId, HeliPose> = HashMap::new();
    let mut police_helis: HashMap<PlayerId, HeliPose> = HashMap::new();
    for live in &mut rounds.list {
        // A hot heist's police helicopter over the robber, once the police come, until
        // the escort has them.
        let hunting = match (&live.round.game, &live.round.phase) {
            (Game::Heist(settings), Phase::Running { start, .. }) if live.escort.is_none() => {
                let level = heist::level(settings.heat());
                level.helicopter && now - start >= f64::from(level.join)
            }
            _ => false,
        };
        let robber = (hunting.then(|| hunted_states.get(&live.round.host))).flatten();
        match robber {
            Some(state) => {
                let (position, velocity) = (state.position, state.velocity);
                let heli = (live.police_heli)
                    .get_or_insert_with(|| Chase::new(position, heading(state.rotation)));
                let ground = terrain.sample(heli.position.x, heli.position.z).0;
                heli.step(position, velocity, ground, dt);
                if due(&mut live.police_heli_sent, now) {
                    let pose = heli.pose(stamp);
                    for &player in &live.round.players {
                        police_helis.insert(player, pose);
                    }
                }
            }
            None => live.police_heli = None,
        }
        // Over the hunted, or a heist's escort waiting over the escape point (until it
        // comes down for the robber).
        let target = if !live.round.running() || live.escort.is_some() {
            None
        } else if live.round.hunt().is_some() {
            let Some(state) = hunted_states.get(&live.round.host) else {
                // (Kept as it was until the hunted's state comes.)
                continue;
            };
            Some((state.position, state.velocity, heading(state.rotation)))
        } else {
            (live.round.escape(events)).map(|p| {
                let ground = terrain.sample(p.x, p.y).0;
                (Vec3::new(p.x, ground, p.y), Vec3::ZERO, 0.0)
            })
        };
        let Some((position, velocity, yaw)) = target else {
            live.heli = None;
            continue;
        };
        let heli = (live.heli).get_or_insert_with(|| Chase::new(position, yaw));
        let ground = terrain.sample(heli.position.x, heli.position.z).0;
        heli.step(position, velocity, ground, dt);
        if due(&mut live.heli_sent, now) {
            let pose = heli.pose(stamp);
            for &player in &live.round.players {
                helis.insert(player, pose);
            }
        }
    }
    // The realms of rounds over go, with their traffic.
    for live in &mut rounds.list {
        if !live.round.running() && live.realm != Realm::NORMAL {
            traffic.realms.remove(&live.realm);
            traffic.police.remove(&live.realm);
            live.realm = Realm::NORMAL;
            live.course = None;
            live.strip = None;
        }
    }
    // Players of a round just over join the lobby already waiting at its marker, if any
    // (keeping its host): one open lobby per event.
    let mut i = 0;
    while i < rounds.list.len() {
        let live = &rounds.list[i];
        let round = &live.round;
        let (event, ended) = (
            round.event,
            matches!(round.phase, Phase::Lobby { last: Some(_) }),
        );
        let waiting = (0..rounds.list.len()).find(|&j| {
            let other = &rounds.list[j];
            j != i
                && live.open()
                && other.open()
                // (A drag strip's lobbies are for two.)
                && (live.round.game.drag().is_none()
                    || round.players.len() + other.round.players.len() <= LANES)
                && other.round.event == event
                && !other.round.running()
                && !round.running()
                && (ended
                    || (j < i && !matches!(other.round.phase, Phase::Lobby { last: Some(_) })))
        });
        if let Some(j) = waiting {
            let gone = rounds.list.remove(i);
            let lobby = &mut rounds.list[if j > i { j - 1 } else { j }];
            lobby.round.players.extend(gone.round.players);
            if ended {
                lobby.round.phase = gone.round.phase;
            }
            lobby.changed = true;
            i = 0;
            continue;
        }
        i += 1;
    }
    // How heists ended, in everyone's chat, whatever world they're in (taken before a
    // round left empty goes).
    let news: Vec<ToClient> = (rounds.list.iter_mut())
        .flat_map(|live| live.news.drain(..))
        .filter(|_| server.chat_on())
        .map(|text| ToClient::Chat { from: SERVER, text })
        .collect();
    rounds.list.retain(|live| !live.round.players.is_empty());
    // Each lobby with its best times.
    for live in &mut rounds.list {
        if live.changed {
            live.round.best = (live.best_key())
                .and_then(|key| rounds.best.get(&key).cloned())
                .unwrap_or_default();
        }
    }

    // Each player in the realm of their round, if it runs.
    let realm_of: HashMap<PlayerId, Realm> = (rounds.list.iter())
        .filter(|live| live.round.running())
        .flat_map(|live| live.round.players.iter().map(|&p| (p, live.realm)))
        .collect();
    let busy: Vec<(PlayerId, u16)> = (rounds.list.iter())
        .flat_map(|live| {
            (live.round.players.iter())
                .filter(|p| !live.bots.contains(p))
                .map(|&p| (p, live.round.event))
        })
        .collect();
    let busy_changed = busy != rounds.busy;
    if busy_changed {
        rounds.busy = busy;
    }
    rounds
        .told_busy
        .retain(|player| present.contains_key(player));
    rounds
        .started
        .retain(|player, _| present.contains_key(player));
    for (entity, mut peer, realm) in &mut peers {
        if peer.name.is_some() {
            for line in &news {
                peer.tell(line);
            }
        }
        let wanted = realm_of.get(&peer.id).copied();
        let ours = wanted.is_some() || rounds.in_realms.contains(&peer.id);
        if ours && realm.copied() != wanted {
            match wanted {
                Some(realm) => commands.entity(entity).insert(realm),
                None => commands.entity(entity).remove::<Realm>(),
            };
        }
        // What R does with their car.
        let running = (rounds.list.iter()).find(|live| live.round.running() && live.has(peer.id));
        // A robber is wanted until the escort has them.
        let wanted =
            running.is_some_and(|live| live.round.heist().is_some() && !live.round.escorted());
        if wanted != peer.wanted {
            peer.wanted = wanted;
            if wanted {
                commands.entity(entity).insert(Wanted);
            } else {
                commands.entity(entity).remove::<Wanted>();
            }
        }
        peer.shadow.rule = running.map_or(ResetRule::Road, |live| {
            live.round.reset_rule(live.course.as_ref(), peer.id)
        });
        // Their car onto its start spot when the round starts (or a time trial starts
        // again), back by the marker when it's over for them (by the marker of the lobby
        // they're in, else of the round they were in).
        let network = network.as_deref();
        let at = |event: u16| events.get(usize::from(event)).map(|event| event.at);
        let running = running.and_then(|live| match live.round.phase {
            Phase::Running { start, .. } => Some((live, start)),
            Phase::Lobby { .. } => None,
        });
        match running {
            Some((live, start)) => {
                let event = live.round.event;
                let key = (event, start, live.round.slot(peer.id));
                if rounds
                    .started
                    .get(&peer.id)
                    .is_none_or(|k| (k.0, k.1) != (event, start))
                {
                    rounds.started.insert(peer.id, key);
                    let course = live.course.as_ref();
                    let slot = live.round.slot(peer.id);
                    // A drag race's cars are staged in their lanes, each by its own length,
                    // and timed from then on.
                    let stage = |shadow: &Shadow| {
                        let strip = live.strip.as_ref()?;
                        Some(strip.stage(slot.min(LANES - 1), shadow.front_z()?))
                    };
                    if let (Some(strip), Some(run)) = (&live.strip, live.round.run()) {
                        peer.timed = Some(Timed::new(strip.clone(), run.green));
                    }
                    let spot = stage(&peer.shadow).or_else(|| {
                        let at = at(event)?;
                        start_spot(&live.round, course, &terrain, network, at, peer.id)
                    });
                    if let Some((at, yaw)) = spot {
                        // (An AI driver's car is put there a frame or two after the start.)
                        let hold = live.round.hold(peer.id) - (now - start) as f32;
                        let spot = Spot {
                            at,
                            yaw,
                            // On a race's grid, the countdown holds the car.
                            parked: live.round.game.race().is_none(),
                            hold: hold.max(0.0),
                        };
                        // A hunt's factory cars, or a race's trim for the players (not the
                        // AI drivers, who drive theirs).
                        let lent = match &live.round.game {
                            Game::Race(race::Settings { cars, .. })
                            | Game::Drag(drag::Settings { cars, .. })
                                if !live.bots.contains(&peer.id) =>
                            {
                                match *cars {
                                    race::Cars::Trim(trim) => {
                                        trim_car(&mut rounds.trims, &catalogue.0, trim)
                                            .map(|(spec, ..)| spec.clone())
                                    }
                                    race::Cars::Own => None,
                                }
                            }
                            _ => (live.round.lent_chassis(&catalogue, peer.id)).map(|chassis| {
                                CarSpec::of(&CarSetup::factory_in(&catalogue, chassis, 0))
                            }),
                        };
                        match lent {
                            Some(spec) => {
                                if let Some(lent) = peer.shadow.lend(spec, &baked, &terrain, spot) {
                                    peer.tell(&ToClient::YourCar(Box::new(lent)));
                                    // (Staged by the lent car's length.)
                                    if let Some((at, yaw)) = stage(&peer.shadow) {
                                        peer.shadow.put(&terrain, Spot { at, yaw, ..spot });
                                    }
                                }
                            }
                            None => peer.shadow.put(&terrain, spot),
                        }
                    }
                }
            }
            None => {
                peer.timed = None;
                if let Some((event, _, slot)) = rounds.started.remove(&peer.id) {
                    let lobby = (rounds.list.iter()).find(|live| live.has(peer.id));
                    let (event, slot) = lobby.map_or((event, slot), |live| {
                        (live.round.event, live.round.slot(peer.id))
                    });
                    if let Some(at) = at(event) {
                        let (at, yaw) = marker_spot(&terrain, network, at, slot);
                        let spot = Spot {
                            at,
                            yaw,
                            parked: true,
                            hold: 0.0,
                        };
                        if let Some(own) = peer.shadow.give_back(&terrain, spot) {
                            peer.tell(&ToClient::YourCar(Box::new(own)));
                        }
                    }
                }
            }
        }
        // The escort comes down for the robber (or, should it not, the car is put at the
        // garage park at once).
        if let Some(&(to, from)) = escorts.get(&peer.id)
            && !peer.shadow.escort(&terrain, to, from)
        {
            let spot = Spot {
                at: to.0,
                yaw: to.1,
                parked: true,
                hold: 0.0,
            };
            peer.shadow.put(&terrain, spot);
        }
        if let Some(&cents) = prizes.get(&peer.id) {
            server.reward(&mut peer, cents, &catalogue);
        }
        if let Some(said) = busted.get(&peer.id) {
            let at = present
                .get(&peer.id)
                .and_then(|p| p.1)
                .map_or(Vec2::ZERO, |p| p.xz());
            server.bust(&mut peer, &terrain, at, said.clone(), &catalogue);
        }
        if let Some((shop, said)) = into_shop.get(&peer.id) {
            peer.tell(&ToClient::IntoShop {
                shop: *shop,
                said: said.clone(),
            });
        }
        if peer.name.is_none() {
            continue;
        }
        if out.contains(&peer.id) {
            peer.tell(&ToClient::Round(None));
        }
        let round = (rounds.list.iter()).find(|live| live.changed && live.has(peer.id));
        if let Some(live) = round {
            peer.tell(&ToClient::Round(Some(live.round.clone())));
        }
        if busy_changed || rounds.told_busy.insert(peer.id) {
            peer.tell(&ToClient::Busy(rounds.busy.clone()));
        }
        if let Some(pose) = helis.get(&peer.id) {
            peer.tell(&ToClient::Heli(*pose));
        }
        if let Some(pose) = police_helis.get(&peer.id) {
            peer.tell(&ToClient::PoliceHeli(*pose));
        }
    }
    for live in &mut rounds.list {
        live.changed = false;
    }
    rounds.in_realms = realm_of.into_keys().collect();
}

/// Whether a helicopter last sent at `sent` (s) is due again at `now` (`HELI_RATE`, a few
/// ms early allowed for the frames' jitter); if so, it counts as sent now.
fn due(sent: &mut f64, now: f64) -> bool {
    let due = now - *sent >= 1.0 / HELI_RATE - 0.004;
    if due {
        *sent = now;
    }
    due
}

/// The route a race's (or time trial's) settings pick at `event`.
fn route_of<'a>(
    events: &'a [Event],
    event: u16,
    settings: &race::Settings,
) -> Option<&'a race::Route> {
    (events.get(usize::from(event)))?
        .routes
        .get(usize::from(settings.route))
}

/// A race's standing at its start: everyone on the grid (`bots` the AI drivers), the clock
/// running from the green light.
fn standing(
    players: &[PlayerId],
    bots: &[PlayerId],
    name: &impl Fn(PlayerId) -> String,
    now: f64,
) -> race::Standing {
    race::Standing {
        racers: (players.iter())
            .map(|&player| Racer {
                player,
                name: name(player),
                gates: 0,
                at: now + COUNTDOWN,
                laps: Vec::new(),
                finished: None,
                left: false,
                ai: bots.contains(&player),
            })
            .collect(),
        closes: None,
    }
}

/// `player` leaves the round: in the lobby someone else hosts it if they did; a hunt under
/// way ends if they were hunted, or if they were the last hunter; a race goes on without
/// them (they're listed as having left), unless nobody's left racing or only AI drivers
/// are; a heist ends (a bust: the robber gave up).
fn leave(
    live: &mut Live,
    player: PlayerId,
    name: &impl Fn(PlayerId) -> String,
    events: &[Event],
    now: f64,
) {
    live.round.players.retain(|&p| p != player);
    live.seen.remove(&player);
    live.changed = true;
    let was_host = live.round.host == player;
    let heist = live.round.heist().is_some();
    if live.round.running() {
        match &mut live.round.phase {
            Phase::Running {
                play: Play::Race(standing),
                ..
            } => {
                if let Some(racer) = standing.racers.iter_mut().find(|r| r.player == player) {
                    racer.left = true;
                }
                let only_ai = (live.round.players.iter()).all(|p| live.bots.contains(p));
                if only_ai || (standing.racers.iter()).all(|r| r.finished.is_some() || r.left) {
                    end_race(live, events);
                }
            }
            Phase::Running {
                play: Play::Drag(run),
                ..
            } => {
                if let Some(lane) = run.lanes.iter_mut().find(|lane| lane.player == player) {
                    lane.left = true;
                }
                // (Nobody left racing but an AI: over.)
                if (live.round.players.iter()).all(|p| live.bots.contains(p)) {
                    end_drag(live);
                }
            }
            &mut Phase::Running { start, .. } if heist => {
                let after = (now - start) as f32;
                end_heist(
                    live,
                    heist::Ending::Busted {
                        after,
                        gave_up: true,
                    },
                );
            }
            _ => {
                if was_host {
                    end_hunt(live, Ending::HuntedLeft);
                } else if live.round.players.len() < 2 {
                    end_hunt(live, Ending::NoHunters);
                }
            }
        }
    }
    // (Never an AI driver.)
    let next = (live.round.players.iter()).find(|p| !live.bots.contains(p));
    if was_host && let Some(&next) = next {
        live.round.host = next;
        live.host_name = name(next);
    }
}

/// The hunt is over: back to its lobby with how it ended (its realm goes afterwards).
fn end_hunt(live: &mut Live, ending: Ending) {
    let outcome = Outcome::Hunt(hunt::Outcome {
        hunted: live.host_name.clone(),
        ending,
    });
    info!("A car hunt ended: {}", outcome.text());
    live.round.phase = Phase::Lobby {
        last: Some(outcome),
    };
    live.changed = true;
}

/// The heist is over: back to the bank's lobby with how it ended (its realm goes
/// afterwards).
fn end_heist(live: &mut Live, ending: heist::Ending) {
    let Some(settings) = live.round.heist() else {
        return;
    };
    let outcome = Outcome::Heist(heist::Outcome {
        robber: live.host_name.clone(),
        loot: settings.loot,
        ending,
    });
    info!("A heist ended: {}", outcome.text());
    if let Outcome::Heist(heist) = &outcome {
        live.news.push(heist.news());
    }
    live.round.phase = Phase::Lobby {
        last: Some(outcome),
    };
    live.changed = true;
}

/// The race (or time trial) is over: back to its lobby with the results.
fn end_race(live: &mut Live, events: &[Event]) {
    let (Some(standing), Some(settings)) = (live.round.standing(), live.round.game.race()) else {
        return;
    };
    let route = (events.get(usize::from(live.round.event)))
        .and_then(|event| event.routes.get(usize::from(settings.route)))
        .map(|route| route.name.clone())
        .unwrap_or_default();
    let results = Outcome::Race(race::Results::of(standing, route));
    info!(
        "A {} ended: {}",
        live.round.game.title().to_lowercase(),
        results.text()
    );
    live.round.phase = Phase::Lobby {
        last: Some(results),
    };
    live.changed = true;
}

/// The drag race is over: back to its lobby with the timeslip.
fn end_drag(live: &mut Live) {
    let Some(run) = live.round.run() else {
        return;
    };
    let slip = Outcome::Drag(Timeslip::of(run));
    info!("A drag race ended: {}", slip.text());
    live.round.phase = Phase::Lobby { last: Some(slip) };
    live.changed = true;
}
