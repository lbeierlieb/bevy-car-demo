//! The car hunt's rules, the hunted's settings and how a round of it ended (the round
//! itself, who's in and how it stands, is `round`'s).
//!
//! A round starts as a lobby at the event's marker: the first one in is the hunted, the
//! rest hunters; the hunted sets the options, may hand the part to another and starts it
//! (with at least one hunter). Running, it's in a realm of its own: everyone starts by the
//! marker, the hunters held for the head start; they win once the hunted's car has been
//! slower than `CAUGHT_SPEED` for `CAUGHT_TIME` (anywhere), or (with `Catch::Tag`) once a
//! hunter's car touches it, the hunted when the time is up. If the hunted leaves, or every hunter, it ends. Then everyone is back at the marker,
//! in its lobby.

use crate::net::wire::{fields, listed, tagged};

/// The hunted is caught slower than this for this long (m/s, s).
pub const CAUGHT_SPEED: f32 = 10.0 / 3.6;
pub const CAUGHT_TIME: f64 = 10.0;
/// What the hunted can set the head start and the time to win to (s).
pub const HEAD_START: (u16, u16) = (0, 120);
pub const DURATION: (u16, u16) = (60, 3600);

/// Which cars are driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cars {
    /// Everyone their own.
    Own,
    /// Everyone a factory-new start car, full and on fresh tires (lent for the round).
    Factory,
}

impl Cars {
    pub const ALL: [Cars; 2] = [Self::Own, Self::Factory];

    pub fn title(self) -> &'static str {
        match self {
            Self::Own => "Player cars",
            Self::Factory => "Factory cars",
        }
    }
}

/// How the hunters catch the hunted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Catch {
    /// Keep them slow (`CAUGHT_SPEED` for `CAUGHT_TIME`).
    Stop,
    /// Touch their car, or keep them slow.
    Tag,
}

impl Catch {
    pub const ALL: [Catch; 2] = [Self::Stop, Self::Tag];

    pub fn title(self) -> &'static str {
        match self {
            Self::Stop => "Stop them",
            Self::Tag => "Tag them",
        }
    }

    /// The rule, for people.
    pub fn rule(self) -> &'static str {
        match self {
            Self::Stop => {
                "The hunted has to get away. The hunters catch them by keeping them slower \
                 than 10 km/h for 10 s."
            }
            Self::Tag => {
                "The hunted has to get away. The hunters catch them by touching their car \
                 (or by keeping them slower than 10 km/h for 10 s)."
            }
        }
    }
}

/// What the hunted sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// How long the hunters are held at the start (s).
    pub head_start: u16,
    /// How long the hunted has to get away, from the end of the head start (s).
    pub duration: u16,
    /// Whether there's traffic (a round's own).
    pub traffic: bool,
    /// Whether a hunter's R calls the rescue helicopter (the time it takes is their
    /// penalty for crashing); the hunted's never does.
    pub hunters_reset: bool,
    pub cars: Cars,
    pub catch: Catch,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            head_start: 10,
            duration: 600,
            traffic: true,
            hunters_reset: true,
            cars: Cars::Own,
            catch: Catch::Tag,
        }
    }
}

impl Settings {
    /// Within what can be set.
    pub fn clamped(self) -> Self {
        Self {
            head_start: self.head_start.clamp(HEAD_START.0, HEAD_START.1),
            duration: self.duration.clamp(DURATION.0, DURATION.1),
            ..self
        }
    }
}

/// How a round ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Ending {
    /// The hunters stopped the hunted, this long after the head start (s).
    Caught(f32),
    /// A hunter (as they were called) touched the hunted's car, this long after the head
    /// start (s).
    Tagged { by: String, after: f32 },
    /// The hunted got away: the time was up.
    Escaped,
    /// The hunted left.
    HuntedLeft,
    /// Every hunter left.
    NoHunters,
}

/// The last round's end, as shown in the lobby afterwards.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// Who was hunted (as they were called).
    pub hunted: String,
    pub ending: Ending,
}

impl Outcome {
    /// For people.
    pub fn text(&self) -> String {
        let name = &self.hunted;
        let time = |after: f32| {
            let after = after.max(0.0) as u32;
            format!("{}:{:02}", after / 60, after % 60)
        };
        match &self.ending {
            Ending::Caught(after) => format!("The hunters caught {name} after {}", time(*after)),
            Ending::Tagged { by, after } => format!("{by} tagged {name} after {}", time(*after)),
            Ending::Escaped => format!("{name} got away"),
            Ending::HuntedLeft => format!("{name} left the hunt: it's over"),
            Ending::NoHunters => format!("Every hunter left: {name} got away"),
        }
    }
}

listed!(Cars, Cars::ALL);

listed!(Catch, Catch::ALL);

fields!(Settings {
    head_start,
    duration,
    traffic,
    hunters_reset,
    cars,
    catch
});

fields!(Outcome { hunted, ending });
tagged!(Ending {
    0 => Caught(after),
    1 => Escaped,
    2 => HuntedLeft,
    3 => NoHunters,
    4 => Tagged { by, after },
});

/// What a player in a car hunt is shown (the server's: see `views`), a part each; each
/// builder's own helpers go beside it, its imports inside it.
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod shown {
    use crate::events::round::{Action, Round};
    use crate::events::view::*;
    use crate::events::views::Viewer;
    use crate::net::protocol::PlayerId;

    // The menus: the window, the central menu's rows, and acts on them.

    /// The window: the lobby, a question, the results.
    pub fn menu(_viewer: &Viewer) -> Option<Menu> {
        None
    }

    /// Rows for the central menu while in the round.
    pub fn central(_viewer: &Viewer) -> Vec<Row> {
        Vec::new()
    }

    /// What `player`'s act in one of the menus above asks, if anything.
    pub fn act(
        _round: &Round,
        _player: PlayerId,
        _act: &MenuAct,
        _catalogue: &crate::catalogue::Shared,
    ) -> Option<Action> {
        None
    }

    // The rules, the bar and the sounds.

    /// What the round changes about playing.
    pub fn rules(_viewer: &Viewer) -> Rules {
        Rules::default()
    }

    /// The bar at the top.
    pub fn hud(_viewer: &Viewer) -> Vec<HudLine> {
        Vec::new()
    }

    /// Sounds at their times.
    pub fn cues(_viewer: &Viewer) -> Vec<Cue> {
        Vec::new()
    }

    // The world and the map.

    /// Things in the world (the round's realm).
    pub fn objects(_viewer: &Viewer) -> Vec<Object> {
        Vec::new()
    }

    /// Marks on the map.
    pub fn marks(_viewer: &Viewer) -> Vec<MapMark> {
        Vec::new()
    }
}
