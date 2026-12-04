//! A player's side of the events: stopped on an event's marker, choose (Enter, the prompt
//! says so) goes in: a hunt's lobby (a window: who's in, the hunted's settings, start); at
//! a race's, asked whether to drive a time trial or race (`racing`); at a drag strip's, its
//! lobby (`strip`); driving off or Esc leaves, back to the prompt. When the round
//! starts, the car goes to its spot (by a hunt's marker, a lent one if the round says so;
//! on a race's grid), held for the head start or the countdown, R as the round allows; a
//! bar at the top says what's what. Once it's over (or left), the car is back by the
//! marker (our own, as it was).

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::hunt::{CAUGHT_TIME, Cars, Catch};
use super::race::{COUNTDOWN, Course};
use super::round::{Action, Game, Phase, Play, Round};
use super::{EventKind, Events};
use crate::car::{Car, Held};
use crate::menu::kit::{self, Panel, Place};
use crate::menu::nav::MenuInput;
use crate::net::protocol::PlayerId;
use crate::net::{Connection, GhostPlayers, Status, WantsGhost};
use crate::shops::{MARKER_RADIUS, MARKER_STOPPED};

/// In a lobby (or asked what to do at a race's marker), driving this far from where the
/// car stood leaves it (m).
const LEAVE: f32 = 8.0;
/// Asking to go in again after this long without an answer (s).
const ASK_AGAIN: f64 = 1.0;
/// The nearest hunter's distance is shown red and yellow within these (m).
const HUNTER_CLOSE: f32 = 50.0;
const HUNTER_NEAR: f32 = 200.0;

pub struct LobbyPlugin;

impl Plugin for LobbyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EventState>()
            .init_resource::<GhostPlayers>()
            .init_resource::<crate::shops::Offer>()
            .add_systems(
                Update,
                (follow, barriers, arrive)
                    .chain()
                    .after(crate::shops::arrive)
                    .in_set(crate::menu::nav::MenuSet::Windows)
                    .run_if(resource_exists::<Connection>),
            )
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// The barriers of the race or time trial we're in while it runs, for our car to run
/// into as the server's cars do (`sim::Barriers`; built once per route).
fn barriers(
    connection: Res<Connection>,
    terrain: Res<crate::terrain::Terrain>,
    mut barriers: ResMut<crate::sim::Barriers>,
    mut built: Local<Vec<super::race::Barrier>>,
) {
    let route = (connection.round.as_ref())
        .filter(|round| round.running() && you(&connection).is_some())
        .and_then(|round| {
            let event = connection.events.get(usize::from(round.event))?;
            event.routes.get(usize::from(round.game.race()?.route))
        });
    match route {
        Some(route) if barriers.0.is_none() || *built != route.barriers => {
            let obstacles = super::race::barrier_obstacles(&route.barriers, &terrain);
            barriers.0 = Some(std::sync::Arc::new(obstacles));
            built.clone_from(&route.barriers);
        }
        Some(_) => {}
        None if barriers.0.is_some() => barriers.0 = None,
        None => {}
    }
}

/// Which course a race is on: event, route, laps.
type CourseKey = (u16, u8, u8);

/// Where we stand with the events.
#[derive(Resource)]
pub struct EventState {
    /// The round as last seen, to notice it starting and ending.
    seen: Option<Round>,
    /// When we last asked to go in (s, `Time<Real>`).
    pub(super) asked: f64,
    /// Where the car stood when the lobby (or the choice at a race's marker) began:
    /// driving off from there leaves it.
    stood: Option<Vec2>,
    /// The server's moves of our car taken up when `stood` was (a move isn't driving off).
    stood_moves: u32,
    /// When the round under way started on our clock (s, `Time<Real>`): what `elapsed`
    /// counts from while the server's clock isn't known. It's only known from other
    /// cars' states (`ToClient::Cars`), so not to a player who never saw another car: a
    /// drag race alone on a server without traffic.
    started: f64,
    /// The race event whose marker we stopped on, asked whether to race or drive a time
    /// trial.
    pub(crate) choosing: Option<usize>,
    /// The course of the race we're in, made from the event's route.
    course: Option<(CourseKey, Course)>,
    /// When each racer passed each of their gates (s, the server's clock), as the round
    /// told: the gaps between them.
    pub(super) gate_times: HashMap<(PlayerId, u16), f64>,
    /// Since when we've been going the wrong way round (s, `Time<Real>`).
    pub(super) wrong_way: Option<f64>,
}

impl Default for EventState {
    fn default() -> Self {
        Self {
            seen: None,
            asked: f64::NEG_INFINITY,
            stood: None,
            stood_moves: 0,
            started: 0.0,
            choosing: None,
            course: None,
            gate_times: HashMap::new(),
            wrong_way: None,
        }
    }
}

impl EventState {
    /// The course of `round`, a race's or time trial's (made once).
    pub(super) fn course(&mut self, connection: &Connection, round: &Round) -> Option<&Course> {
        let settings = round.game.race()?;
        let key = (round.event, settings.route, settings.laps);
        if self.course.as_ref().is_none_or(|(k, _)| *k != key) {
            let event = connection.events.get(usize::from(round.event))?;
            let route = event.routes.get(usize::from(settings.route))?;
            self.course = Some((key, Course::new(route, settings.laps)));
        }
        self.course.as_ref().map(|(_, course)| course)
    }
}

/// The player we are, once joined.
pub(super) fn you(connection: &Connection) -> Option<u32> {
    match connection.status {
        Status::Joined { you } => Some(you),
        _ => None,
    }
}

/// How long the round has been under way (s): by the server's clock, or by ours since
/// we saw it start if the server's isn't known (see `EventState::started`).
pub(super) fn elapsed(connection: &Connection, state: &EventState, start: f64, now: f64) -> f64 {
    (connection.server_time(now)).map_or(now - state.started, |server| server - start)
}

/// Out of the round we're in (told the server; we don't wait for its answer).
pub fn leave(connection: &mut Connection, state: &mut EventState) {
    let in_view = connection.view.is_some();
    if connection.round.take().is_some() || in_view {
        connection.forget_view();
        connection.act(Action::Leave);
        state.asked = f64::NEG_INFINITY;
    }
}

/// When the round under way started (s, the server's clock).
fn start_of(round: Option<&Round>) -> Option<f64> {
    match round?.phase {
        Phase::Running { start, .. } => Some(start),
        Phase::Lobby { .. } => None,
    }
}

/// Stopped on an event's marker, the prompt offers it (`shops::Offer`) and choose goes in:
/// a hunt's or drag strip's asks the server, a race's asks what to do there; in the lobby (or
/// asked), driving off or Esc leaves, back to the prompt. Stopped on a marker or in a
/// lobby, the car is a ghost (several wait there at once).
#[allow(clippy::too_many_arguments)]
pub(super) fn arrive(
    mut connection: ResMut<Connection>,
    events: Res<Events>,
    (mut state, mut offer): (ResMut<EventState>, ResMut<crate::shops::Offer>),
    mut ghost: ResMut<WantsGhost>,
    cars: Query<&Car>,
    mut input: Option<ResMut<MenuInput>>,
    choice: crate::shops::DiscChoice,
    time: Res<Time<Real>>,
    mut presses: Option<ResMut<crate::car::Presses>>,
    prediction: Option<Res<crate::net::predict::Prediction>>,
    spectating: Option<Res<crate::car::Spectating>>,
) {
    offer.event = None;
    let chosen = choice.chosen(input.as_deref());
    let mut back = || input.as_mut().is_some_and(|input| input.take_back());
    let moves = prediction.map_or(0, |prediction| prediction.moves());
    if state.stood_moves != moves {
        state.stood_moves = moves;
        state.stood = None;
    }
    // Stopped on a marker, the parking brake goes on (asked for in the input).
    let mut park = || {
        if let Some(presses) = presses.as_deref_mut() {
            presses.park = true;
        }
    };
    // (Nor while the server has the car: its markers offer nothing.)
    if you(&connection).is_none() || spectating.is_some_and(|s| s.0.is_some()) {
        return;
    }
    let Ok(car) = cars.single() else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let p = car.body.position.xz();
    let stopped = car.body.velocity.length() < MARKER_STOPPED;
    match connection.round.as_ref().map(Round::running) {
        None => {
            if state.choosing.is_some() {
                // Asked what to do at a race's marker.
                ghost.0 = true;
                let stood = *state.stood.get_or_insert(p);
                if p.distance(stood) > LEAVE || back() {
                    state.choosing = None;
                    state.asked = f64::NEG_INFINITY;
                }
                return;
            }
            state.stood = None;
            let on = (events.list.iter())
                .position(|placed| placed.marker.distance(p) < MARKER_RADIUS)
                .filter(|_| stopped);
            if let Some(i) = on {
                ghost.0 = true;
                let event = &events.list[i].event;
                if now - state.asked < ASK_AGAIN {
                    // Asked to go in: waiting for the server's answer.
                } else if chosen {
                    park();
                    if event.kind == EventKind::Race {
                        state.choosing = Some(i);
                    } else {
                        state.asked = now;
                        connection.act(Action::Enter(i as u16));
                    }
                } else {
                    // (Its name floats above the marker.)
                    let what = match event.kind {
                        EventKind::Race => "race or drive a time trial here",
                        EventKind::Hunt => "join the car hunt here",
                        EventKind::Drag => "race the quarter mile here",
                    };
                    offer.event = Some(what.into());
                }
            }
        }
        Some(false) => {
            state.choosing = None;
            ghost.0 = true;
            let stood = *state.stood.get_or_insert(p);
            if p.distance(stood) > LEAVE || back() {
                leave(&mut connection, &mut state);
            }
        }
        Some(true) => {
            state.choosing = None;
            state.stood = None;
        }
    }
}

/// Follows the round: when it starts (or a time trial starts again), the clocks start;
/// hunters are held for the head start, racers for the countdown; R follows the round's
/// rules; in a race without contact the others are ghosts. (The server moves the car.)
pub(super) fn follow(
    connection: Res<Connection>,
    mut state: ResMut<EventState>,
    (mut held, mut ghost_players): (ResMut<Held>, ResMut<GhostPlayers>),
    time: Res<Time<Real>>,
) {
    let now = time.elapsed_secs_f64();
    let you = you(&connection);
    let round = connection.round.clone().filter(|_| you.is_some());
    let you = you.unwrap_or_default();
    let was_running = state.seen.as_ref().is_some_and(Round::running);
    let running = round.as_ref().is_some_and(Round::running);
    let start = start_of(round.as_ref());
    if running && start != start_of(state.seen.as_ref()) {
        state.started = now;
        state.gate_times.clear();
        state.wrong_way = None;
    }
    // (The server puts our car on its spot when a round starts, held as the round says,
    // and back by the marker when it's over: `Yours::moved`.)
    if running != was_running {
        state.stood = None;
    }
    // While it runs: who's held, what R does, whether the others are ghosts.
    held.0 = false;
    ghost_players.0 = false;
    if let Some(round) = round.as_ref().filter(|round| round.running()) {
        let elapsed = elapsed(&connection, &state, start.unwrap_or_default(), now);
        match &round.game {
            Game::Hunt(settings) => {
                let hunted = round.host == you;
                held.0 = !hunted && elapsed < f64::from(settings.head_start);
            }
            // (Only while the cars settle on the line: nothing holds them at the tree.)
            Game::Drag(_) => held.0 = elapsed < super::drag::SETTLE,
            Game::Race(settings) | Game::Trial(settings) => {
                let settings = settings.clone();
                let trial = matches!(round.game, Game::Trial(_));
                held.0 = elapsed < COUNTDOWN;
                ghost_players.0 = !trial && !settings.collisions;
                // When each racer passed their gates, for the gaps.
                for racer in round.standing().iter().flat_map(|s| &s.racers) {
                    if racer.gates > 0 {
                        (state.gate_times)
                            .entry((racer.player, racer.gates))
                            .or_insert(racer.at);
                    }
                }
            }
        }
    }
    state.seen = round;
}

/// A hunt's lobby window, or the bar at the top while it runs.
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut state: ResMut<EventState>,
    time: Res<Time<Real>>,
    cars: Query<&Car>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let (Some(you), Some(round)) = (you(&connection), connection.round.clone()) else {
        return Ok(());
    };
    let Some(event) = connection.events.get(usize::from(round.event)).cloned() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
    let name = |id: u32| {
        if id == you {
            format!("{} (you)", connection.name)
        } else {
            connection.players.get(&id).cloned().unwrap_or_default()
        }
    };
    let hunted_name = name(round.host);
    let we_are_hunted = round.host == you;
    // Races' windows are `racing`'s.
    let Game::Hunt(hunt) = round.game else {
        return Ok(());
    };
    match &round.phase {
        Phase::Lobby { last } => {
            let mut settings = hunt;
            let mut wanted = None;
            let mut leaving = false;
            let title = format!("{} ({})", event.name, event.kind.title());
            Panel::new("event", &title)
                .place(Place::Right)
                .width(440.0)
                .back(Some("Leave"))
                .show(ctx, |ui| {
                    if let Some(last) = last {
                        kit::section(ui, &last.text());
                    }
                    if !we_are_hunted {
                        kit::note(ui, &format!("Waiting for {hunted_name} to start the hunt."));
                    } else if round.players.len() < 2 {
                        kit::note(
                            ui,
                            "Waiting for a hunter: anyone stopping on the marker joins.",
                        );
                    } else if kit::button(ui, "Start the hunt").clicked() {
                        wanted = Some(Action::Start);
                    }
                    leaving = kit::button(ui, "Leave").clicked();
                    kit::note(ui, hunt.catch.rule());
                    kit::section(ui, "Players");
                    for &id in &round.players {
                        let role = if id == round.host { "hunted" } else { "hunter" };
                        if we_are_hunted && id != you {
                            let label = format!("{}: make them the hunted", name(id));
                            if kit::button_with(ui, &label, role).clicked() {
                                wanted = Some(Action::Host(id));
                            }
                        } else {
                            kit::info(ui, &name(id), role);
                        }
                    }
                    kit::section(ui, "Rules");
                    ui.add_enabled_ui(we_are_hunted, |ui| hunt_settings(ui, &mut settings));
                    if !we_are_hunted {
                        kit::note(ui, &format!("{hunted_name} sets these."));
                    }
                });
            if settings != hunt {
                // Shown at once, not only once the server has it.
                if let Some(round) = connection.round.as_mut() {
                    round.game = Game::Hunt(settings);
                }
                connection.act(Action::Game(Game::Hunt(settings)));
            }
            if let Some(action) = wanted {
                connection.act(action);
            }
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
        Phase::Running {
            start,
            play: Play::Hunt { slow },
        } => {
            let elapsed = elapsed(&connection, &state, *start, now);
            let head_start = f64::from(hunt.head_start);
            let left = head_start + f64::from(hunt.duration) - elapsed;
            let mut lines: Vec<(String, Color32)> = Vec::new();
            let white = Color32::WHITE;
            lines.push(if we_are_hunted {
                ("You're hunted: get away!".into(), white)
            } else {
                (format!("Hunt {hunted_name}!"), white)
            });
            if elapsed < head_start {
                let wait = (head_start - elapsed).ceil();
                lines.push(if we_are_hunted {
                    (format!("The hunters go in {wait} s"), white)
                } else {
                    (format!("You go in {wait} s"), Color32::YELLOW)
                });
            } else {
                let left = left.max(0.0) as u32;
                lines.push((format!("{}:{:02} left", left / 60, left % 60), white));
            }
            if we_are_hunted && let Some(distance) = nearest_hunter(&connection, &round, &cars, now)
            {
                // Rounded: the map's positions are a second old, carried on.
                let step = if distance < 100.0 { 5.0 } else { 10.0 };
                let shown = (distance / step).round() * step;
                let color = match distance {
                    d if d < HUNTER_CLOSE => Color32::RED,
                    d if d < HUNTER_NEAR => Color32::YELLOW,
                    _ => white,
                };
                lines.push((format!("Nearest hunter: {shown:.0} m"), color));
            }
            if let Some(since) = slow {
                let server = connection.server_time(now).unwrap_or(*since);
                let caught_in = (CAUGHT_TIME - (server - since)).ceil().max(0.0);
                lines.push(if we_are_hunted {
                    (format!("Too slow! Caught in {caught_in} s"), Color32::RED)
                } else {
                    (
                        format!("{hunted_name} is slow: caught in {caught_in} s"),
                        Color32::LIGHT_GREEN,
                    )
                });
            }
            let mut leaving = false;
            egui::Area::new(egui::Id::new("hunt bar"))
                .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(Color32::from_black_alpha(180))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                for (text, color) in &lines {
                                    ui.label(RichText::new(text).size(18.0).color(*color));
                                }
                                leaving = ui.small_button("Leave the hunt").clicked();
                            });
                        });
                });
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
        Phase::Running { .. } => {}
    }
    Ok(())
}

/// How far the nearest hunter is from our car (m), as the map has them (it shows everyone
/// in a round).
fn nearest_hunter(
    connection: &Connection,
    round: &Round,
    cars: &Query<&Car>,
    now: f64,
) -> Option<f32> {
    let ours = cars.single().ok()?.body.position.xz();
    (connection.on_map(now))
        .filter(|player| player.id != round.host && round.players.contains(&player.id))
        .map(|player| player.position.distance(ours))
        .min_by(f32::total_cmp)
}

/// The hunted's settings, a row each.
fn hunt_settings(ui: &mut egui::Ui, settings: &mut super::hunt::Settings) {
    use super::hunt::{DURATION, HEAD_START};
    let mut head_start = f32::from(settings.head_start);
    let range = f32::from(HEAD_START.0)..=f32::from(HEAD_START.1);
    kit::slider(ui, "Head start", &mut head_start, range, 1.0, |v| {
        format!("{v:.0} s")
    });
    settings.head_start = head_start as _;
    let mut minutes = f32::from(settings.duration / 60);
    let range = f32::from(DURATION.0 / 60)..=f32::from(DURATION.1 / 60);
    kit::slider(ui, "Time to get away", &mut minutes, range, 1.0, |v| {
        format!("{v:.0} min")
    });
    settings.duration = minutes as u16 * 60;
    kit::toggle(ui, "Traffic", &mut settings.traffic);
    kit::toggle(ui, "Hunters can reset (R)", &mut settings.hunters_reset);
    kit::note(
        ui,
        "A helicopter carries a hunter's car back to the road: it takes a while.",
    );
    kit::pick(
        ui,
        "The hunters",
        &mut settings.catch,
        &Catch::ALL,
        |catch| catch.title().to_string(),
    );
    kit::pick(ui, "Cars", &mut settings.cars, &Cars::ALL, |cars| {
        cars.title().to_string()
    });
}
