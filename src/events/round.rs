//! A round of an event, whatever the game: who's in, who decides, the game's settings and
//! how it stands (a lobby at the marker, then under way in a realm of its own, then back
//! in the lobby with how it ended), and what players ask of it.

use super::{drag, hunt, infected, race};
use crate::car::ResetRule;
use crate::net::protocol::PlayerId;

/// What's played in a round, with its settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Game {
    Hunt(hunt::Settings),
    /// A race, racers from the lobby.
    Race(race::Settings),
    /// A time trial: a round of one, private.
    Trial(race::Settings),
    /// A drag race: one against one, or alone.
    Drag(drag::Settings),
    /// Infected: everyone against the spreading infection.
    Infected(infected::Settings),
}

impl Game {
    /// A race's or time trial's settings.
    pub fn race(&self) -> Option<&race::Settings> {
        match self {
            Self::Race(settings) | Self::Trial(settings) => Some(settings),
            Self::Hunt(_) | Self::Drag(_) | Self::Infected(_) => None,
        }
    }

    /// A drag race's settings.
    pub fn drag(&self) -> Option<&drag::Settings> {
        match self {
            Self::Drag(settings) => Some(settings),
            _ => None,
        }
    }

    /// The same game with other settings of its kind, if they are (a hunt's for a hunt,
    /// a race's for a race or time trial).
    pub fn with(&self, other: &Game) -> Option<Game> {
        match (self, other) {
            (Self::Hunt(_), Self::Hunt(s)) => Some(Self::Hunt(s.clone())),
            (Self::Race(_), Self::Race(s) | Self::Trial(s)) => Some(Self::Race(s.clone())),
            (Self::Trial(_), Self::Race(s) | Self::Trial(s)) => Some(Self::Trial(s.clone())),
            (Self::Drag(_), Self::Drag(s)) => Some(Self::Drag(*s)),
            (Self::Infected(_), Self::Infected(s)) => Some(Self::Infected(s.clone())),
            _ => None,
        }
    }

    /// The weather its round is in: the world's, or a state held.
    pub fn weather(&self) -> crate::weather::Source {
        match self {
            Self::Hunt(settings) => settings.weather,
            Self::Race(settings) | Self::Trial(settings) => settings.weather,
            Self::Drag(settings) => settings.weather,
            Self::Infected(settings) => settings.weather,
        }
    }

    /// What it is, for people.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Hunt(_) => "Car hunt",
            Self::Race(_) => "Race",
            Self::Trial(_) => "Time trial",
            Self::Drag(_) => "Drag race",
            Self::Infected(_) => "Infected",
        }
    }
}

/// How a round under way stands, per game.
#[derive(Clone, Debug, PartialEq)]
pub enum Play {
    /// The hunted has been slow since then (s, the server's clock), if they are.
    Hunt { slow: Option<f64> },
    /// A race's or time trial's.
    Race(race::Standing),
    /// A drag race's run.
    Drag(drag::Run),
    /// Who's infected, by whom and when.
    Infected(infected::Spread),
}

/// How a round ended, per game.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Hunt(hunt::Outcome),
    Race(race::Results),
    Drag(drag::Timeslip),
    Infected(infected::Outcome),
}

impl Outcome {
    /// For people, in a line.
    pub fn text(&self) -> String {
        match self {
            Self::Hunt(outcome) => outcome.text(),
            Self::Race(results) => results.text(),
            Self::Drag(slip) => slip.text(),
            Self::Infected(outcome) => outcome.text(),
        }
    }
}

/// How a round stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Waiting at the marker for the host to start it, with how the last round there
    /// ended, if the players came from one.
    Lobby { last: Option<Outcome> },
    /// Under way since `start` on the server's clock (s).
    Running { start: f64, play: Play },
}

/// A round of an event, the server's (players see it as their view, `views::view_of`).
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    /// The event (its place in the server's list).
    pub event: u16,
    /// Who's in, in the order they came (each starts at their own spot).
    pub players: Vec<PlayerId>,
    /// A race's racers (its AI drivers too) in their grid's order while it runs, pole
    /// first (`race::Settings::grid_order` at the start).
    pub grid: Vec<PlayerId>,
    /// Who sets the options and starts it: in a hunt the hunted, unless an AI car is.
    pub host: PlayerId,
    pub game: Game,
    pub phase: Phase,
    /// A race's or time trial's best times on the server (this session), for its route
    /// and traffic, best first.
    pub best: Vec<race::Best>,
    /// How many AI drivers the server takes for it now (its limit for all rounds less
    /// those driving in others: with more set it can't start), and whether its AI drivers'
    /// cars are still being prepared (their engines' maps baked: it can't start before).
    pub ai_room: u8,
    pub preparing: bool,
}

/// What a round at `event` starting at `start` (s, the server's clock) draws its chances by: another
/// number for every round.
pub fn seed(event: u16, start: f64) -> u64 {
    start.to_bits() ^ u64::from(event).rotate_left(48)
}

impl Round {
    /// What it draws its chances by, once it runs (`seed`).
    pub fn seed(&self) -> u64 {
        match self.phase {
            Phase::Running { start, .. } => seed(self.event, start),
            Phase::Lobby { .. } => 0,
        }
    }

    /// Where `player` starts: while a race runs, their place on its grid; else their
    /// place among the players.
    pub fn slot(&self, player: PlayerId) -> usize {
        let on_grid = (self.running())
            .then(|| self.grid.iter().position(|&p| p == player))
            .flatten();
        on_grid
            .or_else(|| self.players.iter().position(|&p| p == player))
            .unwrap_or(0)
    }

    pub fn running(&self) -> bool {
        matches!(self.phase, Phase::Running { .. })
    }

    /// The hunt's settings, if it's a hunt.
    pub fn hunt(&self) -> Option<&hunt::Settings> {
        match &self.game {
            Game::Hunt(settings) => Some(settings),
            _ => None,
        }
    }

    /// The hunted, in a hunt: the host or an AI car (none while an AI car is to be it: it's no
    /// player before the start).
    pub fn hunted(&self) -> Option<PlayerId> {
        let settings = self.hunt()?;
        let Some(slot) = settings.ai_hunted else {
            return Some(self.host);
        };
        // (The AI cars are the last of the players, in their order, and none ever leaves.)
        let first = (self.running())
            .then(|| self.players.len().checked_sub(settings.ai.len()))
            .flatten()?;
        self.players.get(first + usize::from(slot)).copied()
    }

    /// Whether `player`'s car is after others as the round runs: a hunter's in the hunt, an
    /// infected one's in Infected.
    pub fn chases(&self, player: PlayerId) -> bool {
        match (self.hunted(), self.spread()) {
            (Some(hunted), _) => hunted != player,
            (None, Some(spread)) => spread.infected(player),
            (None, None) => false,
        }
    }

    /// Infected's settings, if it's Infected.
    pub fn infected(&self) -> Option<&infected::Settings> {
        match &self.game {
            Game::Infected(settings) => Some(settings),
            _ => None,
        }
    }

    /// Who's infected in Infected under way.
    pub fn spread(&self) -> Option<&infected::Spread> {
        match &self.phase {
            Phase::Running {
                play: Play::Infected(spread),
                ..
            } => Some(spread),
            _ => None,
        }
    }

    /// How the last round ended, in a lobby the players came back to.
    pub fn last(&self) -> Option<&Outcome> {
        match &self.phase {
            Phase::Lobby { last } => last.as_ref(),
            Phase::Running { .. } => None,
        }
    }

    /// What R does for `player` while the round runs (`course`: a race's): in a hunt, the
    /// rescue helicopter takes hunters to the road if the host allows it, never the
    /// hunted; in Infected to the road if allowed (the server keeps it inside the area);
    /// in a race that allows it, to the last gate passed (before any, the grid spot);
    /// never in a time trial.
    pub fn reset_rule(&self, course: Option<&race::Course>, player: PlayerId) -> ResetRule {
        if !self.running() {
            return ResetRule::Road;
        }
        match &self.game {
            Game::Hunt(settings) if settings.hunters_reset && self.chases(player) => {
                ResetRule::Road
            }
            Game::Infected(settings) if settings.resets => ResetRule::Road,
            Game::Infected(_) => ResetRule::Never,
            // (A drag run is over in seconds: a car off the strip waits for its end.)
            Game::Hunt(_) | Game::Trial(_) | Game::Drag(_) => ResetRule::Never,
            Game::Race(settings) => match course {
                Some(course) if settings.resets => {
                    let passed = (self.standing())
                        .and_then(|standing| standing.racers.iter().find(|r| r.player == player))
                        .map_or(0, |racer| usize::from(racer.gates));
                    let (p, yaw) = course.reset_spot(passed, self.slot(player));
                    ResetRule::Spot(p, yaw)
                }
                _ => ResetRule::Never,
            },
        }
    }

    /// How long `player`'s car is held when the round starts (s): a hunter for the head
    /// start, racers for the countdown.
    pub fn hold(&self, player: PlayerId) -> f32 {
        match &self.game {
            Game::Hunt(settings) if self.chases(player) => f32::from(settings.head_start),
            Game::Hunt(_) | Game::Infected(_) => 0.0,
            Game::Race(_) | Game::Trial(_) => race::COUNTDOWN as f32,
            // (Only to settle on the line: nothing holds a car at the tree.)
            Game::Drag(_) => drag::SETTLE as f32,
        }
    }

    /// The trim (its place in the server's catalogue) lent to the round's players (not
    /// to AI drivers, who drive their own), if it lends one: a hunt's, race's, time
    /// trial's or drag race's `Cars::Trim`.
    pub fn lent_trim(&self) -> Option<u16> {
        let cars = match &self.game {
            Game::Hunt(settings) => settings.cars,
            Game::Race(settings) | Game::Trial(settings) => settings.cars,
            Game::Drag(settings) => settings.cars,
            Game::Infected(settings) => settings.cars,
        };
        match cars {
            race::Cars::Trim(trim) => Some(trim),
            race::Cars::Own => None,
        }
    }

    /// The colour of `player`'s name tag while the round runs, if not white: in Infected
    /// once someone is, the infected's and the clean ones'.
    pub fn tag_color(&self, player: PlayerId) -> Option<super::view::Rgba> {
        let spread = self.spread().filter(|spread| spread.picked().is_some())?;
        Some(if spread.infected(player) {
            infected::INFECTED_COLOR
        } else {
            infected::CLEAN_COLOR
        })
    }

    /// The colour mixed into `player`'s car's paint while the round runs, if any: in
    /// Infected the infected's.
    pub fn tint(&self, player: PlayerId) -> Option<super::view::Rgba> {
        (self.spread()?.infected(player)).then_some(infected::INFECTED_TINT)
    }

    /// How a drag race under way stands.
    pub fn run(&self) -> Option<&drag::Run> {
        match &self.phase {
            Phase::Running {
                play: Play::Drag(run),
                ..
            } => Some(run),
            _ => None,
        }
    }

    /// How a race or time trial under way stands.
    pub fn standing(&self) -> Option<&race::Standing> {
        match &self.phase {
            Phase::Running {
                play: Play::Race(standing),
                ..
            } => Some(standing),
            _ => None,
        }
    }
}

/// What a player asks of the events.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Into this event (its place in the list): stopped on its marker. Its lobby, or
    /// asked something first (a race: time trial or race?).
    Enter(u16),
    /// Into the lobby at this event straight (the answer "race" at a race's marker).
    Lobby(u16),
    /// Out of the round they're in.
    Leave,
    /// The host's settings.
    Game(Game),
    /// The host hands their part to this player; in a hunt the hunted's with it (to themselves:
    /// they're hunted again instead of an AI car).
    Host(PlayerId),
    /// The host puts a race's grid in a random order.
    Shuffle,
    /// The host starts the round.
    Start,
    /// A time trial at this event (stopped on its marker): a round of one.
    Trial(u16),
    /// The time trial under way starts again, from the grid.
    Restart,
}
