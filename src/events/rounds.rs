//! The server's side of the events: the rounds of car hunts, Infected, races, time trials
//! and drag races, from the lobby at a marker to the end (see `hunt`, `infected`, `race`,
//! `drag`). Each running round has a realm
//! of its own: its players' entities get its `Realm` (so they see only each other and its
//! traffic), and the traffic has the round's density there (none without traffic).
//! A race's AI drivers (`race::Settings::ai`, set in the lobby) are spawned at its start
//! as players of their own (`Peer::bot`), on the grid where the host has them
//! (`race::Settings::grid_order`; after the players unless set otherwise), and despawned
//! once it's over; the hunt's and Infected's AI cars likewise (`hunt::Settings::ai`,
//! `infected::Settings::ai`), driven by a mind of the round's (`ai::chase`). A race set to one trim for everyone (`race::Settings::cars`) lends
//! the players a stock car of it at the start, as a hunt and a time trial can, and gives
//! them their own back once it's over for them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use super::ai::chase::{self, Ground, Mind, Player, Rule};
use super::ai::roam::{Desk, Not, Work};
use super::ai::{self, Bot, Path, Turns};
use super::drag::{self, LANES, Strip, Timed, Timeslip};
use super::hunt::{self, CAUGHT_SPEED, CAUGHT_TIME, Catch, Ending};
use super::infected;
use super::list::{ai_places, places};
use super::race::shown::menus::marked;
use super::race::{self, BEST_KEPT, Best, COUNTDOWN, Course, FINISH_GRACE, MAX_RACERS, Racer};
use super::round::{Action, Game, Outcome, Phase, Play, Round};
use super::view::{MenuAct, Rgba, View};
use super::views::{self, Viewer};
use super::{Event, EventKind, marker_spot, start_spot};
use crate::car::{CarSetup, ResetRule, heading};
use crate::catalogue::Current;
use crate::heli::{Chase, HeliPose};
use crate::net::bakes::BakedMaps;
use crate::net::protocol::{CarState, PlayerId, ToClient};
use crate::net::server::{Peer, Server};
use crate::net::shadow::{Shadow, Spot};
use crate::physics::collision::Obstacles;
use crate::physics::engine::hardware::EngineHardware;
use crate::spec::CarSpec;
use crate::terrain::Terrain;
use crate::traffic::network::Network;
use crate::traffic::{CarNumbers, Realm, Traffic};

/// How often the hunt's helicopter is sent to the players in the round (per second).
const HELI_RATE: f64 = 15.0;

/// A player asks to enter only this near the event's marker (m): stopped on it, as their
/// game sees it, give or take what their state is behind.
const ENTER_RANGE: f32 = 15.0;
/// A player asked something at a marker is asked no more this far from it (m): they drove
/// off (their game says so sooner).
const ASKED_RANGE: f32 = 40.0;

/// A player asked something of the events: in at a marker, out (`ToServer::EnterEvent`,
/// `LeaveEvent`), or what their act in a menu asks (`views::act_of`).
#[derive(Message, Clone, Debug)]
pub struct EventAction {
    pub player: PlayerId,
    pub action: Action,
}

/// A player did something in the event view's menus (`ToServer::EventAct`).
#[derive(Message, Clone, Debug)]
pub struct EventMenuAct {
    pub player: PlayerId,
    pub act: MenuAct,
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
    /// The cars AI drivers drive and races lend players, by their trim (its place in the
    /// catalogue): what they're built of, their engine's hardware and its fingerprint; and
    /// the fingerprints whose maps the server has.
    trims: HashMap<u16, Trim>,
    ready: HashSet<u64>,
    /// The view each player in a round was last sent (`views`): sent again only when it
    /// differs; none (and told so) once they're in no round.
    views: HashMap<PlayerId, View>,
    /// Each player's latest menu revision sent, and their latest act on a menu taken in
    /// (its `seq`: what their menus ack).
    revs: HashMap<PlayerId, u32>,
    acked: HashMap<PlayerId, u32>,
    /// The players in no round asked something at an event's marker (a race's time
    /// trial or race?), and the event.
    asking: HashMap<PlayerId, u16>,
    /// How many views each player was sent (tests).
    #[cfg(test)]
    views_sent: HashMap<PlayerId, usize>,
}

/// A trim's stock car: what it's built of, its engine's hardware and its fingerprint, and
/// what it needs of a racing line.
type Trim = (CarSpec, EngineHardware, u64, Turns);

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
            let setup = CarSetup::of_trim(catalogue, &made.id)?;
            let turns = Turns::of(&setup);
            let spec = CarSpec::of(&setup);
            let hardware = spec.parts.hardware();
            let print = crate::physics::engine::maps::fingerprint(&hardware);
            Some(new.insert((spec, hardware, print, turns)))
        }
    }
}

/// Spawns an AI driver called `name`, a player of its own (`Peer::bot`) in `spec`'s car
/// driven by what `bot` makes for its player id; its player id.
fn spawn_bot(
    commands: &mut Commands,
    server: &Server,
    (numbers, baked): (&mut CarNumbers, &mut BakedMaps),
    spec: &CarSpec,
    (name, realm): (String, Realm),
    bot: impl FnOnce(PlayerId) -> Bot,
) -> PlayerId {
    let mut shadow = Shadow::direct();
    shadow.set_spec(spec.clone(), baked);
    let id = server.next_player();
    let bot = bot(id);
    // (In its round's realm from the first step: its car starts in that weather, and its
    // brain counts on that grip.)
    commands.spawn((Peer::bot(id, numbers.take(), name, shadow, bot), realm));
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
    /// Each route's barriers as obstacles (`race::barrier_obstacles`).
    barriers: HashMap<(u16, u8), Arc<Obstacles>>,
    /// Each Infected's fence as obstacles, by event.
    fences: HashMap<u16, Arc<Obstacles>>,
    /// And the roads inside for its AI cars, whose ways are worked out at the desk (none on a
    /// server without AI cars).
    grounds: HashMap<u16, Ground>,
    desk: Option<Desk>,
    /// All the map's roads, for the hunts' AI cars (none without a hunt or without AI cars): made
    /// at the desk, once for a server.
    map: Option<Whole>,
}

/// The whole map's ground for AI cars, or its making.
enum Whole {
    Made(Ground),
    Coming(Work<Ground>),
}

/// The threads of the AI cars' desk.
const DESK_THREADS: usize = 2;

impl Lines {
    /// The racing line of `event`'s `route` (their places in the server's lists).
    pub fn get(&self, event: u16, route: u8) -> Option<&Arc<Path>> {
        self.paths.get(&(event, route))
    }

    /// The barriers of `event`'s `route` as obstacles.
    pub fn barriers(&self, event: u16, route: u8) -> Option<&Arc<Obstacles>> {
        self.barriers.get(&(event, route))
    }

    /// The fence of `event`'s area as obstacles.
    pub fn fence(&self, event: u16) -> Option<&Arc<Obstacles>> {
        self.fences.get(&event)
    }

    /// The ground for the AI cars of a round of `rule` at `event`, once it's made.
    fn ground(&self, event: u16, rule: Rule) -> Option<&Ground> {
        match (rule, &self.map) {
            (Rule::Infected { .. }, _) => self.grounds.get(&event),
            (Rule::Hunt { .. }, Some(Whole::Made(ground))) => Some(ground),
            (Rule::Hunt { .. }, _) => None,
        }
    }

    /// A mind for the AI cars of a round of `rule` at `event`.
    fn mind(&self, event: u16, rule: Rule) -> Option<chase::Shared> {
        let mind = Mind::new(self.ground(event, rule)?.clone(), self.desk.clone()?, rule);
        Some(Arc::new(Mutex::new(mind)))
    }

    /// Takes the whole map's ground up once it's made.
    fn take_map(&mut self) {
        let Some(Whole::Coming(work)) = &mut self.map else {
            return;
        };
        match work.take() {
            Ok(ground) => {
                let kb = ground.net.memory() / 1024;
                info!("The AI's roads of the whole map made ({kb} kB)");
                self.map = Some(Whole::Made(*ground));
            }
            Err(Not::Yet) => {}
            // (It failed: no AI cars in the hunts.)
            Err(Not::Ever) => {
                error!("The AI's roads of the whole map couldn't be made");
                self.map = None;
            }
        }
    }
}

/// Builds the racing lines (`Lines`) of the server's events if they aren't yet.
pub fn build_lines(
    mut lines: ResMut<Lines>,
    server: Res<Server>,
    terrain: Res<Terrain>,
    catalogue: Res<Current>,
) {
    lines.take_map();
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
    lines.barriers = (server.events().iter().enumerate())
        .flat_map(|(e, event)| {
            let terrain = &terrain;
            (event.routes.iter().enumerate()).map(move |(r, route)| {
                let obstacles = race::barrier_obstacles(&route.barriers, terrain);
                ((e as u16, r as u8), Arc::new(obstacles))
            })
        })
        .collect();
    lines.fences = (server.events().iter().enumerate())
        .filter_map(|(e, event)| {
            let fence = &event.area.as_ref()?.fence;
            Some((e as u16, Arc::new(race::barrier_obstacles(fence, &terrain))))
        })
        .collect();
    if server.ai_cars() > 0 {
        let started = bevy::platform::time::Instant::now();
        let areas = (server.events().iter().enumerate())
            .filter_map(|(e, event)| Some((e as u16, event.area.as_ref()?)));
        let grounds: HashMap<_, _> = areas
            .filter_map(|(e, area)| {
                let fence = lines.fences.get(&e)?.clone();
                Some((e, Ground::new(&terrain, fence, area)))
            })
            .collect();
        let hunts = (server.events().iter()).any(|event| event.kind == EventKind::Hunt);
        // (Tests: inline, so a run repeats.)
        let desk = (hunts || !grounds.is_empty()).then(|| {
            let desk = lines.desk.get_or_insert_with(|| {
                if cfg!(test) {
                    Desk::here()
                } else {
                    Desk::threads(DESK_THREADS)
                }
            });
            desk.clone()
        });
        if !grounds.is_empty() {
            info!(
                "The AI's roads in {} areas ({} kB) made in {:.0} ms",
                grounds.len(),
                grounds.values().map(|g| g.net.memory()).sum::<usize>() / 1024,
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        lines.grounds = grounds;
        // (Seconds of work: a hunt with AI cars started before it's there waits for it.)
        if let Some(desk) = desk.filter(|_| hunts && lines.map.is_none()) {
            let terrain = terrain.clone();
            lines.map = Some(Whole::Coming(desk.give(move || Ground::whole(&terrain))));
            lines.take_map();
        }
    }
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

impl Rounds {
    /// The race or time trial running in `realm`: its event and route (their places in
    /// the server's lists).
    pub fn course_in(&self, realm: Realm) -> Option<(u16, u8)> {
        (self.list.iter())
            .filter(|live| live.realm == realm && realm != Realm::NORMAL && live.round.running())
            .find_map(|live| Some((live.round.event, live.round.game.race()?.route)))
    }

    /// What players' cars run into in `realm` besides the map: the barriers of the race
    /// running there, or the fence of the Infected running there.
    pub fn barriers_in(&self, realm: Realm, lines: &Lines) -> Option<Arc<Obstacles>> {
        if let Some((event, route)) = self.course_in(realm) {
            return lines.barriers(event, route).cloned();
        }
        (self.list.iter())
            .filter(|live| live.realm == realm && realm != Realm::NORMAL && live.round.running())
            .find(|live| live.round.infected().is_some())
            .and_then(|live| lines.fence(live.round.event).cloned())
    }

    /// Whether players' cars collide in `realm` (not in a race set so they don't).
    pub fn players_collide(&self, realm: Realm) -> bool {
        (self.list.iter())
            .filter(|live| live.realm == realm && realm != Realm::NORMAL)
            .all(|live| live.round.game.race().is_none_or(|race| race.collisions))
    }

    /// What thinks for the AI cars of the hunt or Infected running in `realm`, and its round.
    pub fn mind_in(&self, realm: Realm) -> Option<(&chase::Shared, &Round)> {
        (self.list.iter())
            .filter(|live| live.realm == realm && realm != Realm::NORMAL && live.round.running())
            .find_map(|live| Some((live.mind.as_ref()?, &live.round)))
    }

    /// The colour of `player`'s name tag: white, but where the round running with them in
    /// it says otherwise.
    pub fn tag_color(&self, player: PlayerId) -> Rgba {
        (self.list.iter())
            .find(|live| live.round.running() && live.has(player))
            .and_then(|live| live.round.tag_color(player))
            .unwrap_or(Rgba::WHITE)
    }

    /// The colour the round running with `player` in it mixes into their car's paint, if
    /// any.
    pub fn tint(&self, player: PlayerId) -> Option<Rgba> {
        (self.list.iter())
            .find(|live| live.round.running() && live.has(player))
            .and_then(|live| live.round.tint(player))
    }

    /// The rounds there are.
    pub fn iter(&self) -> impl Iterator<Item = &Round> {
        self.list.iter().map(|live| &live.round)
    }

    /// The view `player` was last sent, if they're in a round.
    #[cfg(test)]
    pub fn view_sent(&self, player: PlayerId) -> Option<&View> {
        self.views.get(&player)
    }

    /// How many views (`ToClient::EventView`, none too) `player` was sent.
    #[cfg(test)]
    pub fn views_sent(&self, player: PlayerId) -> usize {
        self.views_sent.get(&player).copied().unwrap_or(0)
    }
}

/// A round on the server.
struct Live {
    round: Round,
    /// Its realm while it runs.
    realm: Realm,
    /// What a hunt's hunted is called while it runs (kept for the outcome should they leave).
    hunted_name: String,
    /// It changed this frame (its best times are looked up again).
    changed: bool,
    /// The helicopter over the hunted while a hunt runs, and when it was last sent (s).
    heli: Option<Chase>,
    heli_sent: f64,
    /// A race's course while it runs, and where each racer's car was last seen (map x, z).
    course: Option<Course>,
    seen: HashMap<PlayerId, Vec2>,
    /// A race's, hunt's or Infected's AI drivers while it runs (players of their own, after the
    /// others); a drag race's AI opponent.
    bots: Vec<PlayerId>,
    /// What thinks for a hunt's or Infected's AI cars while it runs.
    mind: Option<chase::Shared>,
    /// A drag race's strip while it runs.
    strip: Option<Arc<Strip>>,
    /// When each racer passed each of their gates (s), and since when each has been going
    /// the wrong way, while a race runs.
    gate_times: HashMap<(PlayerId, u16), f64>,
    wrong: HashMap<PlayerId, f64>,
}

impl Live {
    fn new(event: u16, player: PlayerId, game: Game) -> Self {
        Self {
            round: Round {
                event,
                players: vec![player],
                host: player,
                game,
                phase: Phase::Lobby { last: None },
                best: Vec::new(),
                grid: Vec::new(),
                ai_room: 0,
                preparing: false,
            },
            realm: Realm::NORMAL,
            hunted_name: String::new(),
            changed: true,
            heli: None,
            heli_sent: f64::NEG_INFINITY,
            course: None,
            seen: HashMap::new(),
            bots: Vec::new(),
            mind: None,
            strip: None,
            gate_times: HashMap::new(),
            wrong: HashMap::new(),
        }
    }

    fn has(&self, player: PlayerId) -> bool {
        self.round.players.contains(&player)
    }

    /// Whether others can join it in its lobby (a time trial is private).
    fn open(&self) -> bool {
        !matches!(self.round.game, Game::Trial(_))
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
    (mut traffic, mut weather): (ResMut<Traffic>, ResMut<crate::weather::Realms>),
    (mut numbers, mut baked): (ResMut<CarNumbers>, ResMut<BakedMaps>),
    (time, fixed, terrain): (Res<Time<Real>>, Res<Time<Fixed>>, Res<Terrain>),
    (network, catalogue, lines): (Option<Res<Network>>, Res<Current>, Res<Lines>),
    (mut actions, mut menu_acts): (MessageReader<EventAction>, MessageReader<EventMenuAct>),
    mut contacts: ResMut<crate::net::server::Contacts>,
    mut peers: Query<(Entity, &mut Peer, Option<&Realm>)>,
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
    // Which way the cars go (x, z), for the wrong way round a race.
    let velocities: HashMap<PlayerId, Vec2> = (peers.iter())
        .filter_map(|(_, peer, _)| Some((peer.id, peer.state?.velocity.xz())))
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

    // Asked at a marker: not once gone, or far from it.
    rounds.asking.retain(|player, &mut event| {
        let at = present.get(player).and_then(|p| p.1);
        let marker = events.get(usize::from(event)).map(|event| event.at);
        at.zip(marker)
            .is_some_and(|(at, marker)| at.xz().distance(marker) < ASKED_RANGE)
    });
    // The ones gone from the server leave their rounds.
    for live in &mut rounds.list {
        for player in live.round.players.clone() {
            if !present.contains_key(&player) {
                leave(live, player, &name, events);
            }
        }
    }
    // What players asked, and what they did in their rounds' menus (as what they ask of
    // the events, their games say: worked out in turn, so each act sees the ones before).
    let asked: Vec<(PlayerId, Result<Action, MenuAct>)> = (actions.read())
        .map(|EventAction { player, action }| (*player, Ok(action.clone())))
        .chain((menu_acts.read()).map(|&EventMenuAct { player, act }| (player, Err(act))))
        .collect();
    for (player, asked) in asked {
        let action = match asked {
            Ok(action) => action,
            Err(act) => {
                let acked = rounds.acked.entry(player).or_default();
                *acked = (*acked).max(act.seq);
                let live = rounds.list.iter().find(|live| live.has(player));
                let action = match live {
                    Some(live) => views::act_of(&live.round, player, &act, &catalogue.0),
                    None => (rounds.asking.get(&player)).and_then(|&event| {
                        let asker = asker(&rounds.list, events, event, player);
                        views::asked_act(&asker, &act)
                    }),
                };
                match action {
                    Some(action) => action,
                    None => continue,
                }
            }
        };
        let mine = rounds.list.iter().position(|live| live.has(player));
        // The event at `event`, if the player's car is at its marker.
        let near = |event: u16| {
            (events.get(usize::from(event)))
                .zip(present.get(&player).and_then(|p| p.1))
                .filter(|(event, at)| event.at.distance(at.xz()) < ENTER_RANGE)
                .map(|(event, _)| event)
        };
        // (Asked something at a marker, a player is asked no more once they answer, go in
        // anywhere or leave.)
        rounds.asking.remove(&player);
        match action {
            Action::Enter(event) | Action::Lobby(event) => {
                let straight = matches!(action, Action::Lobby(_));
                let Some(near) = near(event) else {
                    continue;
                };
                let kind = near.kind;
                // The most racers the lobby's route has grid spots for, or players of a hunt or
                // Infected the parking lot.
                let room = |live: &Live| {
                    if matches!(kind, EventKind::Hunt | EventKind::Infected) {
                        return places(near.starts());
                    }
                    let route = (live.round.game.race())
                        .and_then(|settings| route_of(events, live.round.event, settings));
                    route.map_or(MAX_RACERS, |route| route.spots())
                };
                if mine.is_some() {
                    continue;
                }
                // Asked first (a race: time trial or race?), unless this is the answer.
                if !straight && views::asks(near) {
                    rounds.asking.insert(player, event);
                    continue;
                }
                // (A drag strip's lobby is for two: the next ones in get another.)
                let lobby = (rounds.list.iter_mut()).find(|live| {
                    live.round.event == event
                        && !live.round.running()
                        && live.open()
                        && (kind != EventKind::Drag || live.round.players.len() < LANES)
                });
                match lobby {
                    Some(live) if live.round.players.len() < room(live) => {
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
                            EventKind::Drag => Game::Drag(default()),
                            EventKind::Infected => Game::Infected(default()),
                        };
                        rounds.list.push(Live::new(event, player, game));
                    }
                }
            }
            Action::Trial(event) => {
                if mine.is_none() && near(event).is_some_and(|e| e.kind == EventKind::Race) {
                    let game = Game::Trial(default());
                    rounds.list.push(Live::new(event, player, game));
                }
            }
            Action::Leave => {
                if let Some(i) = mine {
                    leave(&mut rounds.list[i], player, &name, events);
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
                    // AI cars on the start spots the players leave, as many as the server takes.
                    let most = ai_places(starts_of(events, live.round.event), humans)
                        .min(ai_cars.saturating_sub(elsewhere));
                    let trims = catalogue.trims.len();
                    live.round.game = match game {
                        Game::Hunt(settings) => {
                            let mut settings = settings.clamped(most, trims, start_trim);
                            settings.tidy(&live.round.players);
                            Game::Hunt(settings)
                        }
                        Game::Infected(settings) => {
                            Game::Infected(settings.clamped(most, trims, start_trim))
                        }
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
                        // No AI drivers, no grid; a lent car one of the catalogue's trims.
                        Game::Trial(settings) => {
                            let mut settings = settings.clamped(routes);
                            settings.clamp_ai(0, catalogue.trims.len(), start_trim);
                            settings.grid = None;
                            Game::Trial(settings)
                        }
                        // An AI opponent only while the host is alone, if the server
                        // takes one.
                        Game::Drag(settings) => Game::Drag(settings.clamped(
                            catalogue.trims.len(),
                            start_trim,
                            humans == 1 && ai_cars > elsewhere,
                        )),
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
                    match &mut live.round.game {
                        Game::Hunt(settings) => {
                            settings.hunted = Some(race::Entrant::Player(other));
                        }
                        _ => live.round.host = other,
                    }
                    live.changed = true;
                }
            }
            Action::Shuffle => {
                if let Some(live) = mine.map(|i| &mut rounds.list[i])
                    && live.round.host == player
                    && !live.round.running()
                    && let Game::Race(settings) = &mut live.round.game
                {
                    let seed = now.to_bits() ^ u64::from(player).rotate_left(32);
                    settings.shuffle(&live.round.players, seed);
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
                    Game::Trial(_) | Game::Drag(_) => 1,
                    Game::Hunt(_) | Game::Race(_) | Game::Infected(_) => 2,
                };
                // The AI drivers count, within the server's limit; the cars (theirs and any
                // lent to the players) must be ready.
                let ai = match &live.round.game {
                    Game::Race(settings) => settings.ai.len(),
                    Game::Drag(settings) => usize::from(settings.ai.is_some()),
                    Game::Infected(settings) => settings.ai.len(),
                    Game::Hunt(settings) => settings.ai.len(),
                    Game::Trial(_) => 0,
                };
                if live.round.host != player
                    || live.round.running()
                    || live.round.players.len() + ai < fewest
                    || live.round.preparing
                    || (ai > 0 && elsewhere + ai > ai_cars)
                {
                    continue;
                }
                let event = events.get(usize::from(live.round.event));
                // The round's realm (taken once it starts).
                let realm = Realm(rounds.realm + 1);
                // The AI cars of a hunt or Infected, players of their own after the others, in
                // their trims' stock cars.
                if let Some((drivers, rule)) = chasing(&live.round.game).filter(|_| ai > 0) {
                    let Some(mind) = lines.mind(live.round.event, rule) else {
                        continue;
                    };
                    let round = now.to_bits() ^ u64::from(live.round.event).rotate_left(48);
                    let mut bots = Vec::new();
                    for (slot, driver) in drivers.iter().enumerate() {
                        let Some((spec, ..)) =
                            trim_car(&mut rounds.trims, &catalogue.0, driver.trim)
                        else {
                            continue;
                        };
                        let (skill, _) = ai::skill(ai::BEST, round, slot);
                        bots.push(spawn_bot(
                            &mut commands,
                            &server,
                            (&mut numbers, &mut baked),
                            spec,
                            (ai::name(slot), realm),
                            |id| Bot::Chase(Box::new(Player::new(id, mind.clone(), skill))),
                        ));
                    }
                    live.round.players.extend(&bots);
                    live.bots = bots;
                    live.mind = Some(mind);
                }
                let play = match &live.round.game {
                    Game::Hunt(_) => {
                        live.hunted_name = match live.round.quarry() {
                            Some(race::Entrant::Ai(slot)) => {
                                marked(&ai::name(usize::from(slot)), true)
                            }
                            Some(race::Entrant::Player(player)) => name(player),
                            None => String::new(),
                        };
                        Play::Hunt { slow: None }
                    }
                    // (Fenced in to its area: none, none to play.)
                    Game::Infected(_) => {
                        if event.and_then(|event| event.area.as_ref()).is_none() {
                            continue;
                        }
                        Play::Infected(default())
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
                                (name.clone(), realm),
                                |_| bot,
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
                        // trims' stock cars (by their places in the settings).
                        let mut bots = Vec::new();
                        let mut by_slot = vec![None; settings.ai.len()];
                        if ai > 0 {
                            let line = lines.get(live.round.event, settings.route).cloned();
                            let path = line.unwrap_or_else(|| {
                                // (Never so: `build_lines` runs first.)
                                let half_width = ai::widest(&catalogue.0);
                                Arc::new(Path::new(&course, &terrain, half_width))
                            });
                            let barriers = lines.barriers(live.round.event, settings.route);
                            let mut eased: HashMap<u16, Arc<Path>> = HashMap::default();
                            let round = now.to_bits() ^ u64::from(live.round.event).rotate_left(48);
                            for (slot, driver) in settings.ai.iter().enumerate() {
                                let Some((spec, .., turns)) =
                                    trim_car(&mut rounds.trims, &catalogue.0, driver.trim)
                                else {
                                    continue;
                                };
                                // (The line eased for a car whose lock doesn't turn it.)
                                let path = (eased.entry(driver.trim)).or_insert_with(|| {
                                    let none = Arc::new(Obstacles::default());
                                    let barriers = barriers.unwrap_or(&none);
                                    path.for_car(*turns, &terrain, barriers)
                                });
                                let (skill, reaction) = ai::skill(settings.ai_skill, round, slot);
                                let bot = Bot::new(path.clone(), skill, reaction);
                                let name = ai::name(slot);
                                let id = spawn_bot(
                                    &mut commands,
                                    &server,
                                    (&mut numbers, &mut baked),
                                    spec,
                                    (name.clone(), realm),
                                    |_| bot,
                                );
                                by_slot[slot] = Some(id);
                                bots.push((id, name));
                            }
                        }
                        // Everyone on the grid in the host's order.
                        live.round.grid = (settings.grid_order(&live.round.players).iter())
                            .filter_map(|&entrant| match entrant {
                                race::Entrant::Player(player) => Some(player),
                                race::Entrant::Ai(slot) => *by_slot.get(usize::from(slot))?,
                            })
                            .collect();
                        live.round.players.extend(bots.iter().map(|(id, _)| *id));
                        live.bots = bots.iter().map(|(id, _)| *id).collect();
                        live.course = Some(course);
                        live.seen.clear();
                        live.gate_times.clear();
                        live.wrong.clear();
                        let name = |player| match bots.iter().find(|(id, _)| *id == player) {
                            Some((_, name)) => name.clone(),
                            None => name(player),
                        };
                        Play::Race(standing(&live.round.grid, &live.bots, &name, now))
                    }
                };
                rounds.realm += 1;
                live.realm = realm;
                let traffic_on = match &live.round.game {
                    Game::Hunt(settings) => settings.traffic,
                    Game::Infected(settings) => settings.traffic,
                    Game::Race(settings) | Game::Trial(settings) => settings.traffic,
                    // (Nothing else on the strip.)
                    Game::Drag(_) => false,
                };
                let cars = if traffic_on { traffic.cars } else { 0 };
                traffic.realms.insert(live.realm, cars);
                // Its weather: the world's ("current weather"), or the state chosen.
                weather.set(live.realm, live.round.game.weather());
                live.round.phase = Phase::Running { start: now, play };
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
                    live.gate_times.clear();
                    live.wrong.clear();
                    live.round.phase = Phase::Running {
                        start: now,
                        play: Play::Race(standing(&live.round.players, &[], &name, now)),
                    };
                    live.changed = true;
                }
            }
        }
    }

    // Tagged: a hunter's car touched the hunted's on the server; infected: an infected
    // car touched a clean one.
    for (a, b) in std::mem::take(&mut contacts.0) {
        let Some(live) = (rounds.list.iter_mut()).find(|live| live.has(a) && live.has(b)) else {
            continue;
        };
        if let Phase::Running {
            play: Play::Infected(spread),
            ..
        } = &mut live.round.phase
        {
            let (by, whom) = match (spread.infected(a), spread.infected(b)) {
                (true, false) => (a, b),
                (false, true) => (b, a),
                _ => continue,
            };
            let called = |player| marked(&name(player), live.bots.contains(&player));
            spread.infections.push(infected::Infection {
                whom,
                name: called(whom),
                by: Some((by, called(by))),
                at: now,
            });
            live.changed = true;
            continue;
        }
        let (Phase::Running { start, .. }, Some(settings)) = (&live.round.phase, live.round.hunt())
        else {
            continue;
        };
        let hunter = match (live.round.chases(a), live.round.chases(b)) {
            (true, false) => a,
            (false, true) => b,
            _ => continue,
        };
        let hunting = *start + f64::from(settings.head_start);
        if settings.catch == Catch::Tag && now >= hunting {
            let by = marked(&name(hunter), live.bots.contains(&hunter));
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
        let Game::Hunt(settings) = &live.round.game else {
            continue;
        };
        let hunted = live.round.hunted();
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
        let speed = hunted.and_then(|hunted| present.get(&hunted)?.2);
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
    // Infected under way: the first one infected once the spread time is up; over when
    // the time is up, or nobody's clean.
    for live in &mut rounds.list {
        let Game::Infected(settings) = &live.round.game else {
            continue;
        };
        let Phase::Running {
            start,
            play: Play::Infected(spread),
        } = &mut live.round.phase
        else {
            continue;
        };
        let players = &live.round.players;
        match spread.picked() {
            None if now >= *start + f64::from(settings.spread) => {
                let seed = start.to_bits() ^ u64::from(live.round.event).rotate_left(48);
                if let Some(whom) = infected::pick(players, seed) {
                    spread.infections.push(infected::Infection {
                        whom,
                        name: marked(&name(whom), live.bots.contains(&whom)),
                        by: None,
                        at: now,
                    });
                    live.changed = true;
                }
            }
            None => {}
            Some(picked) => {
                let ending = if now >= picked + f64::from(settings.duration) {
                    infected::Ending::TimeUp
                } else if players.iter().all(|&p| spread.infected(p)) {
                    infected::Ending::AllInfected
                } else {
                    continue;
                };
                end_infected(live, ending, &name);
            }
        }
    }
    // The races under way: who went through their next gate, who's through, is it over?
    let mut new_best: Vec<(BestKey, Best)> = Vec::new();
    for live in &mut rounds.list {
        let positions: Vec<(PlayerId, Vec2)> = (live.round.players.iter())
            .filter_map(|&p| Some((p, present.get(&p)?.1?.xz())))
            .collect();
        let key = live.best_key();
        // (The car a time trial's laps are driven in, for its best times.)
        let car = match live.round.lent_trim() {
            Some(trim) => race::shown::menus::trim_name(&catalogue.0, trim),
            None => race::OWN_CAR.to_string(),
        };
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
            let velocity = velocities.get(&player).copied().unwrap_or_default();
            if race::wrong_way(course, usize::from(racer.gates), at, velocity) {
                live.wrong.entry(player).or_insert(now);
            } else {
                live.wrong.remove(&player);
            }
            let Some(before) = before.filter(|_| now >= go && racer.finished.is_none()) else {
                continue;
            };
            let passed = usize::from(racer.gates);
            if !course.next(passed).crossed(before, at) {
                continue;
            }
            racer.gates += 1;
            racer.at = now;
            live.gate_times.insert((player, racer.gates), now);
            live.changed = true;
            if course.ends_lap(passed + 1) {
                let lap = (now - go) as f32 - racer.laps.iter().sum::<f32>();
                racer.laps.push(lap);
                if let Some(key) = key.filter(|_| matches!(live.round.game, Game::Trial(_))) {
                    new_best.push((
                        key,
                        Best {
                            name: racer.name.clone(),
                            car: car.clone(),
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
    // The AI drivers of rounds over go.
    for live in &mut rounds.list {
        if live.round.running() || live.bots.is_empty() {
            continue;
        }
        live.mind = None;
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
    // Each lobby's AI drivers: no more than the start's spots the players leave, their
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
        let most = ai_places(starts_of(events, live.round.event), humans);
        // (A hunt's AI cars need the whole map's roads: not there yet just after the server's
        // start.)
        let mut preparing = chasing(&live.round.game).is_some_and(|(drivers, rule)| {
            !drivers.is_empty() && lines.ground(live.round.event, rule).is_none()
        });
        // The trims its AI drivers drive, and the one lent to its players.
        let lent = live.round.lent_trim();
        let drivers: Vec<u16> = match &mut live.round.game {
            Game::Race(settings) => {
                if settings.ai.len() + humans > spots {
                    settings.ai.truncate(spots.saturating_sub(humans));
                    live.changed = true;
                }
                // The host's grid order of the racers there are now: who left gone (back
                // at the bottom should they come again), who came since at the bottom.
                if let Some(grid) = &settings.grid {
                    let order = settings.grid_order(&live.round.players);
                    if *grid != order {
                        settings.grid = Some(order);
                        live.changed = true;
                    }
                }
                settings.ai.iter().map(|driver| driver.trim).collect()
            }
            Game::Drag(settings) => {
                if humans > 1 && settings.ai.take().is_some() {
                    live.changed = true;
                }
                settings.ai.iter().map(|driver| driver.trim).collect()
            }
            Game::Hunt(settings) => {
                if settings.ai.len() > most {
                    settings.ai.truncate(most);
                    live.changed = true;
                }
                // (The hunted gone, or no room for its AI car any more: the host's it.)
                live.changed |= settings.tidy(&live.round.players);
                settings.ai.iter().map(|driver| driver.trim).collect()
            }
            Game::Infected(infected::Settings { ai, .. }) => {
                if ai.len() > most {
                    ai.truncate(most);
                    live.changed = true;
                }
                ai.iter().map(|driver| driver.trim).collect()
            }
            Game::Trial(_) => Vec::new(),
        };
        for trim in drivers.into_iter().chain(lent) {
            let Some((_, hardware, print, _)) = trim_car(&mut rounds.trims, &catalogue.0, trim)
            else {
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
        match (list.iter_mut()).find(|b| (&b.name, &b.car) == (&best.name, &best.car)) {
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
    let states: HashMap<PlayerId, CarState> = (peers.iter())
        .filter_map(|(_, peer, _)| Some((peer.id, peer.state?)))
        .collect();
    let mut helis: HashMap<PlayerId, HeliPose> = HashMap::new();
    let names: HashMap<PlayerId, String> = (present.iter())
        .map(|(&player, (name, ..))| (player, name.clone()))
        .collect();
    for live in &mut rounds.list {
        let target = if !live.round.running() || live.round.hunt().is_none() {
            None
        } else {
            let Some(state) = live.round.hunted().and_then(|hunted| states.get(&hunted)) else {
                // (Kept as it was until the hunted's state comes.)
                continue;
            };
            Some((state.position, state.velocity, heading(state.rotation)))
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
            weather.set(live.realm, crate::weather::Source::World);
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
        let wanted = realm_of.get(&peer.id).copied();
        let ours = wanted.is_some() || rounds.in_realms.contains(&peer.id);
        if ours && realm.copied() != wanted {
            match wanted {
                Some(realm) => commands.entity(entity).insert(realm),
                // (The AI cars of a round just over are despawned above.)
                None => commands.entity(entity).try_remove::<Realm>(),
            };
        }
        // What R does with their car (in a round fenced in to an area, to the road spot
        // inside nearest the car).
        let running = (rounds.list.iter()).find(|live| live.round.running() && live.has(peer.id));
        let area = running
            .and_then(|live| events.get(usize::from(live.round.event)))
            .and_then(|event| event.area.as_ref());
        let position = peer.shadow.position().map(|p| p.xz());
        let inside = area
            .zip(position)
            .and_then(|(area, p)| area.nearest_spot(p));
        peer.shadow.rule = running.map_or(ResetRule::Road, |live| {
            match (live.round.reset_rule(live.course.as_ref(), peer.id), area) {
                (ResetRule::Road, Some(_)) => {
                    inside.map_or(ResetRule::Never, |(p, yaw)| ResetRule::Spot(p, yaw))
                }
                (rule, _) => rule,
            }
        });
        // A car out of its round's area anyway (over the fence) is put back inside.
        if let (Some(area), Some(p), Some((at, yaw))) = (area, position, inside)
            && !area.contains(p)
            && rounds.started.contains_key(&peer.id)
        {
            info!("Player {}'s car was out of the area: put back", peer.id);
            peer.shadow.put(
                &terrain,
                Spot {
                    at,
                    yaw,
                    parked: false,
                    hold: 0.0,
                    start: false,
                },
            );
        }
        // Their car onto its start spot when the round starts (or a time trial starts
        // again), back by the marker when it's over for them (by the marker of the lobby
        // they're in, else of the round they were in).
        let network = network.as_deref();
        let at = |event: u16| events.get(usize::from(event)).map(Event::marker);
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
                        let starts = starts_of(events, event);
                        start_spot(&terrain, &live.round, course, starts, at, peer.id)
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
                            // A round starts with the engine running.
                            start: true,
                        };
                        // The trim lent to the players (not the AI drivers, who drive
                        // theirs).
                        let lent = (live.round.lent_trim())
                            .filter(|_| !live.bots.contains(&peer.id))
                            .and_then(|trim| trim_car(&mut rounds.trims, &catalogue.0, trim))
                            .map(|(spec, ..)| spec.clone());
                        match lent {
                            Some(spec) => {
                                if let Some(lent) =
                                    peer.shadow.lend(spec, &mut baked, &terrain, spot)
                                {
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
                        let markers = server.marker_points();
                        let (at, yaw) = marker_spot(&terrain, network, at, &markers, slot);
                        let spot = Spot {
                            at,
                            yaw,
                            parked: true,
                            hold: 0.0,
                            start: false,
                        };
                        if let Some(own) = peer.shadow.give_back(&terrain, spot) {
                            peer.tell(&ToClient::YourCar(Box::new(own)));
                        }
                    }
                }
            }
        }
        if peer.name.is_none() {
            continue;
        }
        if busy_changed || rounds.told_busy.insert(peer.id) {
            peer.tell(&ToClient::Busy(rounds.busy.clone()));
        }
        if let Some(pose) = helis.get(&peer.id) {
            peer.tell(&ToClient::Heli(*pose));
        }
        // What they're shown of their round, if it changed.
        if peer.bot.is_some() {
            continue;
        }
        let asked = (rounds.asking.get(&peer.id))
            .and_then(|&event| views::asked_view(&asker(&rounds.list, events, event, peer.id)));
        let mut view = (rounds.list.iter().find(|live| live.has(peer.id)))
            .map(|live| {
                views::view_of(&Viewer {
                    round: &live.round,
                    player: peer.id,
                    now,
                    events,
                    course: live.course.as_ref(),
                    strip: live.strip.as_deref(),
                    gate_times: &live.gate_times,
                    wrong_way: (live.wrong.get(&peer.id))
                        .is_some_and(|&since| now - since >= race::WRONG_TIME),
                    bots: &live.bots,
                    names: &names,
                    cars: &states,
                    catalogue: &catalogue.0,
                })
            })
            .or(asked);
        if let Some(menu) = view.as_mut().and_then(|view| view.menu.as_mut()) {
            let last = (rounds.views.get(&peer.id)).and_then(|view| view.menu.as_ref());
            let acked = rounds.acked.get(&peer.id).copied().unwrap_or_default();
            views::stamp(menu, last, rounds.revs.entry(peer.id).or_default(), acked);
        }
        if rounds.views.get(&peer.id) != view.as_ref() {
            peer.tell(&ToClient::EventView(view.clone().map(Box::new)));
            match view {
                Some(view) => rounds.views.insert(peer.id, view),
                None => rounds.views.remove(&peer.id),
            };
            #[cfg(test)]
            {
                *rounds.views_sent.entry(peer.id).or_default() += 1;
            }
        }
    }
    rounds
        .views
        .retain(|player, _| present.contains_key(player));
    (rounds.revs).retain(|player, _| present.contains_key(player));
    (rounds.acked).retain(|player, _| present.contains_key(player));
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

/// What `player`, asked something at `event`'s marker, is shown it from (`list`: the
/// rounds, to count who's there).
fn asker<'a>(list: &[Live], events: &'a [Event], event: u16, player: PlayerId) -> views::Asker<'a> {
    let here = (list.iter())
        .filter(|live| live.round.event == event)
        .map(|live| {
            (live.round.players.iter())
                .filter(|p| !live.bots.contains(p))
                .count()
        })
        .sum();
    views::Asker {
        event,
        player,
        events,
        here,
    }
}

/// Where a round of the hunt or Infected at `event` starts (`Event::starts`).
fn starts_of(events: &[Event], event: u16) -> &[(Vec2, f32)] {
    (events.get(usize::from(event))).map_or(&[], |event| event.starts())
}

/// The AI cars of the games with chasers, and what they go by.
fn chasing(game: &Game) -> Option<(&[race::AiDriver], Rule)> {
    match game {
        Game::Hunt(settings) => {
            let tag = settings.catch == Catch::Tag;
            let head_start = f32::from(settings.head_start);
            Some((&settings.ai, Rule::Hunt { tag, head_start }))
        }
        Game::Infected(settings) => {
            let spread = f32::from(settings.spread);
            Some((&settings.ai, Rule::Infected { spread }))
        }
        Game::Race(_) | Game::Trial(_) | Game::Drag(_) => None,
    }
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
/// way ends if they were hunted, if they were the last hunter, or once only AI cars are left; a race goes on without
/// them (they're listed as having left), unless nobody's left racing; Infected goes on while
/// there's an infected and a clean one. Any ends once only AI drivers are left.
fn leave(live: &mut Live, player: PlayerId, name: &impl Fn(PlayerId) -> String, events: &[Event]) {
    let hunted = live.round.hunted() == Some(player);
    live.round.players.retain(|&p| p != player);
    live.seen.remove(&player);
    live.changed = true;
    let was_host = live.round.host == player;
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
            Phase::Running {
                play: Play::Infected(spread),
                ..
            } => {
                let players = &live.round.players;
                let ending = match spread.picked() {
                    // (Nobody left but AI cars: over.)
                    _ if players.iter().all(|p| live.bots.contains(p)) => {
                        Some(infected::Ending::TooFew)
                    }
                    None if players.len() < 2 => Some(infected::Ending::TooFew),
                    None => None,
                    Some(_) if players.iter().all(|&p| !spread.infected(p)) => {
                        Some(infected::Ending::InfectedLeft)
                    }
                    Some(_) if players.iter().all(|&p| spread.infected(p)) => {
                        Some(infected::Ending::AllInfected)
                    }
                    Some(_) => None,
                };
                if let Some(ending) = ending {
                    end_infected(live, ending, name);
                }
            }
            _ => {
                let players = &live.round.players;
                let only_ai = players.iter().all(|p| live.bots.contains(p));
                if hunted {
                    end_hunt(live, Ending::HuntedLeft);
                } else if only_ai || players.len() < 2 {
                    end_hunt(live, Ending::NoHunters);
                }
            }
        }
    }
    // (Never an AI driver.)
    let next = (live.round.players.iter()).find(|p| !live.bots.contains(p));
    if was_host && let Some(&next) = next {
        live.round.host = next;
    }
}

/// The hunt is over: back to its lobby with how it ended (its realm goes afterwards).
fn end_hunt(live: &mut Live, ending: Ending) {
    let outcome = Outcome::Hunt(hunt::Outcome {
        hunted: live.hunted_name.clone(),
        ending,
    });
    info!("A car hunt ended: {}", outcome.text());
    live.round.phase = Phase::Lobby {
        last: Some(outcome),
    };
    live.changed = true;
}

/// The round of Infected is over: back to its lobby with how it ended (`name`: what the
/// players still in are called).
fn end_infected(live: &mut Live, ending: infected::Ending, name: &impl Fn(PlayerId) -> String) {
    let Some(spread) = live.round.spread() else {
        return;
    };
    let name = |player| marked(&name(player), live.bots.contains(&player));
    let outcome = Outcome::Infected(infected::Outcome::of(
        ending,
        spread,
        &live.round.players,
        name,
    ));
    info!("A round of Infected ended: {}", outcome.text());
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
