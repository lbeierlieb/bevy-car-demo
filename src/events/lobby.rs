//! A player's side of the events, whatever the game: stopped on an event's marker, choose
//! (Enter, the prompt the server gave says so) goes in: the server answers with what we're
//! shown (`view::View`: its lobby, or a question first), its menu drawn by `menus`;
//! driving off or Esc leaves, back to the prompt. Under way (the view's rules say
//! `private`), the server puts our car where the game wants it, holds it and says what R
//! does; we follow the view's rules (held, others ghosts) and its barriers; the bar at the
//! top says what's what (the view's, `bar`). Once it's over (or left), the server puts the
//! car back by the marker (our own, as it was).

use bevy::prelude::*;

use super::Events;
use super::view::ObjectKind;
use crate::car::{Car, Held};
use crate::menu::nav::MenuInput;
use crate::net::{Connection, GhostPlayers, Status, WantsGhost};
use crate::shops::{MARKER_RADIUS, MARKER_STOPPED};

/// In a lobby (or asked what to do at a race's marker), driving this far from where the
/// car stood leaves it (m).
const LEAVE: f32 = 8.0;
/// Asking to go in again after this long without an answer (s).
const ASK_AGAIN: f64 = 1.0;

pub struct LobbyPlugin;

impl Plugin for LobbyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            crate::net::client::reset::<EventState>.in_set(crate::net::client::Leaving::Reset),
        );
        app.init_resource::<EventState>()
            .init_resource::<GhostPlayers>()
            .init_resource::<crate::shops::Offer>()
            .add_systems(
                Update,
                (follow, barriers, arrive.in_set(crate::net::client::Wishing))
                    .chain()
                    .after(crate::shops::arrive)
                    .in_set(crate::menu::nav::MenuSet::Windows)
                    .run_if(resource_exists::<Connection>),
            );
    }
}

/// The barriers among the view's things in the world (a race's or time trial's while it
/// runs), for our car to run into as the server's cars do (`sim::Barriers`; built anew
/// when they change).
fn barriers(
    connection: Res<Connection>,
    terrain: Res<crate::terrain::Terrain>,
    mut barriers: ResMut<crate::sim::Barriers>,
    mut built: Local<Vec<super::barriers::Barrier>>,
) {
    let wanted: Vec<super::barriers::Barrier> = (connection.view.as_ref())
        .filter(|_| you(&connection).is_some())
        .map(|view| {
            (view.objects.iter())
                .filter_map(|object| match object.kind {
                    ObjectKind::Barrier { at, out, width } => {
                        Some(super::barriers::Barrier { at, out, width })
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    if wanted.is_empty() {
        if barriers.0.is_some() {
            barriers.0 = None;
            built.clear();
        }
    } else if barriers.0.is_none() || *built != wanted {
        let obstacles = super::barriers::barrier_obstacles(&wanted, &terrain);
        barriers.0 = Some(std::sync::Arc::new(obstacles));
        *built = wanted;
    }
}

/// Where we stand with the events.
#[derive(Resource)]
pub struct EventState {
    /// Whether we were in a round under way as last seen, to notice it starting and
    /// ending.
    seen_running: bool,
    /// When we last asked to go in (s, `Time<Real>`).
    pub(super) asked: f64,
    /// Where the car stood when the lobby (or the choice at a race's marker) began:
    /// driving off from there leaves it.
    stood: Option<Vec2>,
    /// The server's moves of our car taken up when `stood` was (a move isn't driving off).
    stood_moves: u32,
}

impl Default for EventState {
    fn default() -> Self {
        Self {
            seen_running: false,
            asked: f64::NEG_INFINITY,
            stood: None,
            stood_moves: 0,
        }
    }
}

/// The player we are, once joined.
pub(super) fn you(connection: &Connection) -> Option<u32> {
    match connection.status {
        Status::Joined { you } => Some(you),
        _ => None,
    }
}

/// Out of the round we're in (told the server; we don't wait for its answer).
pub fn leave(connection: &mut Connection, state: &mut EventState) {
    if connection.view.is_some() {
        connection.leave_event();
        state.asked = f64::NEG_INFINITY;
    }
}

/// Stopped on an event's marker, the prompt offers it (`shops::Offer`, the server's words)
/// and choose asks the server to go in; in the lobby (or asked something there), driving
/// off or Esc leaves, back to the prompt. Stopped on a marker or in a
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
            presses.counters.press(crate::car::Button::Park);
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
    // Where we are: in a round under way (in a world of its own), in a lobby (or asked
    // something at a marker), or out.
    let running = connection.in_private_round();
    let waiting = !running && connection.view.is_some();
    if running {
        state.stood = None;
    } else if waiting {
        ghost.0 = true;
        let stood = *state.stood.get_or_insert(p);
        if p.distance(stood) > LEAVE || back() {
            leave(&mut connection, &mut state);
        }
    } else {
        state.stood = None;
        let on = (events.list.iter())
            .position(|placed| placed.marker.distance(p) < MARKER_RADIUS)
            .filter(|_| stopped);
        if let Some(i) = on {
            ghost.0 = true;
            if now - state.asked < ASK_AGAIN {
                // Asked to go in: waiting for the server's answer.
            } else if chosen {
                park();
                state.asked = now;
                connection.enter_event(i as u16);
            } else {
                // (Its name floats above the marker.)
                offer.event = Some(events.list[i].event.look.prompt.clone());
            }
        }
    }
}

/// Follows the round: held and the others ghosts as the view's rules say. (The server moves the car, holds
/// it, `Car::hold`, and says what R does.)
pub(super) fn follow(
    connection: Res<Connection>,
    mut state: ResMut<EventState>,
    (mut held, mut ghost_players): (ResMut<Held>, ResMut<GhostPlayers>),
    time: Res<Time<Real>>,
) {
    let now = time.elapsed_secs_f64();
    let you = you(&connection);
    let running = you.is_some() && connection.in_private_round();
    let was_running = state.seen_running;
    // (The server puts our car on its spot when a round starts, held as the round says,
    // and back by the marker when it's over: `Yours::moved`.)
    if running != was_running {
        state.stood = None;
    }
    // Whether we're held, whether the others are ghosts: as the view's rules say.
    let rules = (connection.view.as_ref())
        .filter(|_| you.is_some())
        .map(|view| &view.rules);
    held.0 = (rules.and_then(|rules| rules.held_until)).is_some_and(|until| {
        super::objects::clock_now(&connection, until.clock, now).is_none_or(|t| t < until.at)
    });
    ghost_players.0 = rules.is_some_and(|rules| rules.ghost_players);
    state.seen_running = running;
}
