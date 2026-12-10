//! The server's side of the event view (`view`): what each player in a round is shown,
//! built every frame by `view_of` from the round and handed out part by part to the
//! game's own builders (`hunt::shown`, `race::shown` for races and time trials,
//! `drag::shown`, `infected::shown`), and what they did in a menu handed to the game's `act`. `run_rounds`
//! sends a player their view when it differs from the last one sent (`ToClient::EventView`),
//! none once they're in no round.

use std::collections::HashMap;

use super::drag::Strip;
use super::race::Course;
use super::round::{Action, Game, Round};
use super::view::{Menu, MenuAct, View};
use super::{Event, EventKind, drag, hunt, infected, race};
use crate::catalogue::Shared;
use crate::net::protocol::{CarState, PlayerId};

/// What one player's view of a round is built from.
pub struct Viewer<'a> {
    /// The round, and the player the view is for.
    pub round: &'a Round,
    pub player: PlayerId,
    /// The server's clock now (s): what `Time`s on `Clock::Server` count on (a round's
    /// start and a race's gate times are on it).
    pub now: f64,
    /// The server's events (the round's is `event()`).
    pub events: &'a [Event],
    /// A race's (or time trial's) course and a drag race's strip, while it runs.
    pub course: Option<&'a Course>,
    pub strip: Option<&'a Strip>,
    /// When each racer passed each of their gates (s, the server's clock): the gaps.
    pub gate_times: &'a HashMap<(PlayerId, u16), f64>,
    /// The player has been going the wrong way round the course for a while.
    pub wrong_way: bool,
    /// The round's AI players (a race's AI drivers, a drag race's opponent).
    pub bots: &'a [PlayerId],
    /// Every player's name (AI drivers' too), and their car as the server has it.
    pub names: &'a HashMap<PlayerId, String>,
    pub cars: &'a HashMap<PlayerId, CarState>,
    /// What cars and parts there are (trims' names).
    pub catalogue: &'a Shared,
}

impl Viewer<'_> {
    /// The round's event.
    pub fn event(&self) -> Option<&Event> {
        self.events.get(usize::from(self.round.event))
    }

    /// Whether the view is for the round's host (in a hunt, the hunted).
    pub fn hosting(&self) -> bool {
        self.round.host == self.player
    }

    /// When the round started (s, the server's clock), while it runs.
    pub fn start(&self) -> Option<f64> {
        match self.round.phase {
            super::round::Phase::Running { start, .. } => Some(start),
            super::round::Phase::Lobby { .. } => None,
        }
    }

    /// A player's name ("" if unknown).
    pub fn name(&self, player: PlayerId) -> &str {
        self.names.get(&player).map_or("", String::as_str)
    }
}

/// Builds a game's view from its module's `shown` builders, a part each.
macro_rules! built {
    ($game:ident, $viewer:expr) => {
        View {
            menu: $game::shown::menu($viewer),
            central: $game::shown::central($viewer),
            hud: $game::shown::hud($viewer),
            rules: $game::shown::rules($viewer),
            cues: $game::shown::cues($viewer),
            objects: $game::shown::objects($viewer),
            marks: $game::shown::marks($viewer),
        }
    };
}

/// What `viewer.player` is shown of their round.
pub fn view_of(viewer: &Viewer) -> View {
    match viewer.round.game {
        Game::Hunt(_) => built!(hunt, viewer),
        Game::Race(_) | Game::Trial(_) => built!(race, viewer),
        Game::Drag(_) => built!(drag, viewer),
        Game::Infected(_) => built!(infected, viewer),
    }
}

/// What `player`'s act in a menu of `round` asks, as what players ask of the events (run
/// with the rest), if anything: the game's `act` says (`catalogue`: what cars there are).
pub fn act_of(
    round: &Round,
    player: PlayerId,
    act: &MenuAct,
    catalogue: &Shared,
) -> Option<Action> {
    let action = match round.game {
        Game::Hunt(_) => hunt::shown::act(round, player, act, catalogue),
        Game::Race(_) | Game::Trial(_) => race::shown::act(round, player, act, catalogue),
        Game::Drag(_) => drag::shown::act(round, player, act, catalogue),
        Game::Infected(_) => infected::shown::act(round, player, act, catalogue),
    };
    if action.is_none() {
        bevy::log::debug!("Player {player}'s menu act taken by nothing: {act:?}");
    }
    action
}

/// Gives the menu built for a player its revision and ack: the last one sent's revision
/// if it's the same, else the next (`rev`, the player's latest); `acked`, their latest act
/// taken in.
pub fn stamp(menu: &mut Menu, last: Option<&Menu>, rev: &mut u32, acked: u32) {
    menu.acked = acked;
    if let Some(last) = last {
        menu.rev = last.rev;
        if menu == last {
            return;
        }
    }
    *rev += 1;
    menu.rev = *rev;
}

/// A player stopped at an event's marker, in no round, asked what to do there (a race's
/// time trial or race): what their view is built from.
pub struct Asker<'a> {
    /// The event (its place in `events`), and the player.
    pub event: u16,
    pub player: PlayerId,
    pub events: &'a [Event],
    /// How many players are in rounds at the event.
    pub here: usize,
}

impl Asker<'_> {
    /// The event.
    pub fn event(&self) -> Option<&Event> {
        self.events.get(usize::from(self.event))
    }
}

/// What a player asked at an event's marker is shown, if anything (a race's question).
pub fn asked_view(asker: &Asker) -> Option<View> {
    let menu = match asker.event()?.kind {
        EventKind::Race => race::shown::question(asker),
        EventKind::Hunt | EventKind::Drag | EventKind::Infected => None,
    };
    Some(View {
        menu: Some(menu?),
        ..View::default()
    })
}

/// What a player asked at an event's marker asks with their act on its question, if
/// anything.
pub fn asked_act(asker: &Asker, act: &MenuAct) -> Option<Action> {
    let action = match asker.event()?.kind {
        EventKind::Race => race::shown::answer(asker, act),
        EventKind::Hunt | EventKind::Drag | EventKind::Infected => None,
    };
    if action.is_none() {
        bevy::log::debug!("Player {}'s answer taken by nothing: {act:?}", asker.player);
    }
    action
}

/// Whether the event at `event` asks a player stopped on its marker something before
/// they're in a round (a race: time trial or race?).
pub fn asks(event: &Event) -> bool {
    event.kind == EventKind::Race
}

/// Calls `then` with `player`'s view of `round` built from these (no cars, courses or
/// bots), for the builders' tests.
#[cfg(test)]
pub fn viewing<R>(
    round: &Round,
    player: PlayerId,
    events: &[Event],
    names: &HashMap<PlayerId, String>,
    catalogue: &Shared,
    then: impl FnOnce(&Viewer) -> R,
) -> R {
    then(&Viewer {
        round,
        player,
        now: 0.0,
        events,
        course: None,
        strip: None,
        gate_times: &HashMap::new(),
        wrong_way: false,
        bots: &[],
        names,
        cars: &HashMap::new(),
        catalogue,
    })
}
