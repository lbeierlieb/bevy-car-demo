//! The car hunt's rules, the hunted's settings and how a round of it ended (the round
//! itself, who's in and how it stands, is `round`'s).
//!
//! A round starts as a lobby at the event's marker: the first one in hosts it, sets the options,
//! says who is hunted (`Settings::hunted`: themselves to begin with, another player or an AI car)
//! and starts it (with at least one hunter); all the others hunt. Running, it's in a realm of
//! its own: everyone starts on the marker's parking lot (`list::lot_starts`), the hunters held
//! for the head start; they win once the hunted's car has been slower than `CAUGHT_SPEED` for
//! `CAUGHT_TIME` (anywhere), or (with `Catch::Tag`) once a hunter's car touches it, the hunted
//! when the time is up. If the hunted leaves, or every hunter, or every player, it ends. Then
//! everyone is back at the marker, in its lobby.
//!
//! The host can add AI cars (`Settings::ai`), players like the others once it runs: how they hunt
//! is `ai::hunt`'s, how the hunted one gets away `ai::hunted`'s.

use super::race::{AiDriver, Entrant, clamp_ai};
use crate::net::protocol::PlayerId;

/// The hunted is caught slower than this for this long (m/s, s).
pub const CAUGHT_SPEED: f32 = 10.0 / 3.6;
pub const CAUGHT_TIME: f64 = 10.0;
/// What the host can set the head start and the time to win to (s).
pub const HEAD_START: (u16, u16) = (0, 120);
pub const DURATION: (u16, u16) = (60, 3600);

/// Which cars are driven: everyone their own, or everyone lent a stock car of one trim
/// (a race's choice).
pub use super::race::Cars;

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

/// What the host sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// How long the hunters are held at the start (s).
    pub head_start: u16,
    /// How long the hunted has to get away, from the end of the head start (s).
    pub duration: u16,
    /// Whether there's traffic (a round's own). Not with AI cars.
    pub traffic: bool,
    /// Whether a hunter's R calls the rescue helicopter (the time it takes is their
    /// penalty for crashing); the hunted's never does.
    pub hunters_reset: bool,
    pub cars: Cars,
    pub catch: Catch,
    /// The round's weather: the world's as it comes, or a state held all through.
    pub weather: crate::weather::Source,
    /// The AI cars (a race's list: no difficulty here, user's decision).
    pub ai: Vec<AiDriver>,
    /// Who is hunted, everyone else hunting (none: the host). `tidy` lets go of one that's gone.
    pub hunted: Option<Entrant>,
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
            weather: crate::weather::Source::World,
            ai: Vec::new(),
            hunted: None,
        }
    }
}

impl Settings {
    /// The hunted back to being the host if it's an AI car that isn't there any more or none of the
    /// `players`; whether that changed anything.
    pub fn tidy(&mut self, players: &[PlayerId]) -> bool {
        let there = match self.hunted {
            None => return false,
            Some(Entrant::Player(player)) => players.contains(&player),
            Some(Entrant::Ai(slot)) => usize::from(slot) < self.ai.len(),
        };
        if !there {
            self.hunted = None;
        }
        !there
    }

    /// The AI car at `slot` was taken out of `ai`: the hunted stays who it was, or is the host again if
    /// it was that one.
    fn removed_ai(&mut self, slot: usize) {
        if let Some(Entrant::Ai(i)) = self.hunted {
            self.hunted = match usize::from(i).cmp(&slot) {
                std::cmp::Ordering::Less => self.hunted,
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(Entrant::Ai(i - 1)),
            };
        }
    }

    /// Within what can be set, at most `most` AI cars, theirs and the lent car among the
    /// catalogue's `trims` (`start`, the start car's, instead of one that isn't).
    pub fn clamped(mut self, most: usize, trims: usize, start: u16) -> Self {
        clamp_ai(&mut self.ai, &mut self.traffic, most);
        super::race::known_trims(&mut self.ai, &mut self.cars, trims, start);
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
    /// Every hunter left, or everyone but AI cars.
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

/// What a player in a car hunt is shown (the server's: see `views`), a part each; each
/// builder's own helpers go beside it, its imports inside it.
pub mod shown {
    use crate::events::race::Entrant;
    use crate::events::race::shown::menus as race;
    use crate::events::round::{Action, Round};
    use crate::events::view::*;
    use crate::events::views::Viewer;
    use crate::net::protocol::PlayerId;

    // The menus: the window, the central menu's rows, and acts on them.

    /// The lobby's menu id, its width, and its rows' ids.
    mod menus {
        pub const LOBBY: u16 = 1;
        pub const WIDTH: f32 = 440.0;

        /// The rows' ids (each player's is `race`'s `player_row`).
        pub mod rows {
            pub const LAST: u16 = 1;
            pub const WAITING: u16 = 2;
            pub const START: u16 = 3;
            pub const RULE: u16 = 4;
            pub const PLAYERS: u16 = 5;
            pub const RULES: u16 = 6;
            pub const HEAD_START: u16 = 10;
            pub const DURATION: u16 = 11;
            pub const TRAFFIC: u16 = 12;
            pub const RESETS: u16 = 13;
            pub const RESETS_NOTE: u16 = 14;
            pub const CATCH: u16 = 15;
            pub const CARS: u16 = 16;
            pub const WHO_SETS: u16 = 17;
            pub const LENT: u16 = 18;
            pub const WEATHER: u16 = 19;
            pub const ADD_AI: u16 = 20;
            pub const NO_AI: u16 = 21;
            pub const NO_TRAFFIC: u16 = 22;
            /// Each AI car's part (its slot on from here): hunted or hunter.
            pub const AI_PARTS: u16 = 0x100;
        }

        pub use crate::events::race::shown::menus::player_row;

        #[cfg(test)]
        mod tests {
            use std::collections::HashMap;

            use super::{player_row, rows};
            use crate::events::hunt::Settings;
            use crate::events::hunt::shown::{act, menu};
            use crate::events::round::{Action, Game, Phase, Round};
            use crate::events::view::{Act, LEAVE, MenuAct, RowKind};
            use crate::events::views::viewing;

            /// The lobby as the hunted and a hunter see it, and the hunted's acts: only the
            /// hunted starts and sets the rules (shown greyed out to the others), hands the
            /// part over with a hunter's row; a setting changed is the settings with it.
            #[test]
            fn the_hunted_sets_the_hunt() {
                let events = crate::events::parse("hunt 0 0 0 Hunt").unwrap();
                let catalogue = crate::catalogue::builtin();
                let names = HashMap::from([(1, "Anna".to_string()), (2, "Ben".to_string())]);
                let mut round = Round {
                    event: 0,
                    players: vec![1],
                    host: 1,
                    game: Game::Hunt(Settings::default()),
                    phase: Phase::Lobby { last: None },
                    best: Vec::new(),
                    grid: Vec::new(),
                    ai_room: 0,
                    preparing: false,
                };
                let alone = viewing(&round, 1, &events, &names, &catalogue, menu).unwrap();
                assert_eq!(alone.title, "Hunt (Car hunt)");
                assert!(alone.row(rows::START).is_none(), "no hunter yet");
                assert!(matches!(
                    alone.row(rows::WAITING).unwrap().kind,
                    RowKind::Note(_)
                ));
                assert!(alone.row(LEAVE).is_some());
                round.players.push(2);
                let hunted = viewing(&round, 1, &events, &names, &catalogue, menu).unwrap();
                let hunter = viewing(&round, 2, &events, &names, &catalogue, menu).unwrap();
                assert!(hunted.row(rows::START).is_some());
                assert!(hunter.row(rows::START).is_none());
                assert!(hunted.row(rows::TRAFFIC).unwrap().enabled);
                assert!(!hunter.row(rows::TRAFFIC).unwrap().enabled);
                assert_eq!(
                    hunter.row(rows::WHO_SETS).unwrap().kind,
                    RowKind::Note("Anna sets these.".into())
                );
                assert_eq!(
                    hunted.row(player_row(2)).unwrap().kind,
                    RowKind::Button {
                        label: "Ben: make them the hunted".into(),
                        detail: "hunter".into()
                    }
                );
                let on = |row, what| {
                    let done = MenuAct {
                        menu: hunted.id,
                        rev: hunted.rev,
                        seq: 1,
                        row,
                        act: what,
                    };
                    act(&round, 1, &done, &catalogue)
                };
                assert_eq!(on(rows::START, Act::Press), Some(Action::Start));
                assert_eq!(on(player_row(2), Act::Press), Some(Action::Host(2)));
                let changed = |settings| Some(Action::Game(Game::Hunt(settings)));
                assert_eq!(
                    on(rows::TRAFFIC, Act::Toggle(false)),
                    changed(Settings {
                        traffic: false,
                        ..Settings::default()
                    })
                );
                assert_eq!(
                    on(rows::DURATION, Act::Slide(15.0)),
                    changed(Settings {
                        duration: 900,
                        ..Settings::default()
                    })
                );
                assert_eq!(on(rows::RULE, Act::Press), None);
                // The cars: player cars, then every trim of the catalogue, lent to all.
                let RowKind::Choice { options, index, .. } = &hunted.row(rows::CARS).unwrap().kind
                else {
                    panic!("a choice of cars");
                };
                assert_eq!((options.len(), *index), (catalogue.trims.len() + 1, 0));
                assert_eq!(options[0], "Player cars");
                assert!(hunted.row(rows::LENT).is_none());
                let lent = Settings {
                    cars: crate::events::race::Cars::Trim(2),
                    ..Settings::default()
                };
                assert_eq!(on(rows::CARS, Act::Choose(3)), changed(lent.clone()));
                // A trim the catalogue doesn't have: the start car's.
                let unknown = Settings {
                    cars: crate::events::race::Cars::Trim(u16::MAX),
                    ..Settings::default()
                };
                assert_eq!(
                    unknown.clamped(0, catalogue.trims.len(), 7).cars,
                    crate::events::race::Cars::Trim(7)
                );
                assert_eq!(lent.clone().clamped(0, catalogue.trims.len(), 7), lent);
            }
        }
    }

    /// `player`'s or an AI car's part in the hunt, in its row `id` of the lobby, called `name` there:
    /// for the host a button that makes a hunter the hunted (`ask`: what it says).
    fn part(id: u16, (name, ask): (String, String), hunted: bool, hosting: bool) -> Row {
        match (hunted, hosting) {
            (true, _) => Row::info(id, name, "hunted"),
            (false, true) => Row::button_with(id, ask, "hunter"),
            (false, false) => Row::info(id, name, "hunter"),
        }
    }

    /// The window: the lobby (with how the last round ended), the host's to set.
    pub fn menu(viewer: &Viewer) -> Option<Menu> {
        use super::{Cars, Catch, DURATION, HEAD_START};
        use crate::events::round::Phase;
        use menus::{player_row, rows};
        let round = viewer.round;
        let Phase::Lobby { last } = &round.phase else {
            return None;
        };
        let settings = round.hunt()?;
        let event = viewer.event()?;
        let called = |player: PlayerId| crate::events::race::shown::menus::called(viewer, player);
        let host = called(round.host);
        let quarry = round.quarry()?;
        let hosting = viewer.hosting();
        let mut list = Vec::new();
        if let Some(last) = last {
            list.push(Row::section(rows::LAST, last.text()));
        }
        if !hosting {
            let text = format!("Waiting for {host} to start the hunt.");
            list.push(Row::note(rows::WAITING, text));
        } else if round.players.len() + settings.ai.len() < 2 {
            let text = "Waiting for someone to play with: anyone stopping on the marker joins, or \
                        add an AI driver.";
            list.push(Row::note(rows::WAITING, text));
        } else if let Some(why) = race::too_many(&settings.ai, round) {
            list.push(Row::warning(rows::WAITING, why));
        } else if round.preparing {
            list.push(Row::note(rows::WAITING, "Preparing the cars…"));
        } else {
            list.push(Row::button(rows::START, "Start the hunt"));
        }
        list.push(Row::button(LEAVE, "Leave"));
        list.push(Row::note(rows::RULE, settings.catch.rule()));
        list.push(Row::section(rows::PLAYERS, "Players"));
        for &player in &round.players {
            let name = called(player);
            let ask = if player == viewer.player {
                format!("{name}: be the hunted")
            } else {
                format!("{name}: make them the hunted")
            };
            let hunted = quarry == Entrant::Player(player);
            list.push(part(player_row(player), (name, ask), hunted, hosting));
        }
        // (Adding one turns the traffic off, `clamp_ai`: nothing to find out first.)
        let add = (rows::ADD_AI, rows::NO_AI);
        list.extend(race::ai_cars(viewer, &settings.ai, false, add, |slot| {
            let (id, slot) = (rows::AI_PARTS + slot as u16, slot as u8);
            let name = format!("    {}", crate::events::ai::name(usize::from(slot)));
            let ask = "    Make them the hunted".to_string();
            Some(part(id, (name, ask), quarry == Entrant::Ai(slot), hosting))
        }));
        list.push(Row::section(rows::RULES, "Rules"));
        let with_ai = !settings.ai.is_empty();
        let range = |(lo, hi): (u16, u16), per: u16| (f32::from(lo / per), f32::from(hi / per));
        let (lo, hi) = range(HEAD_START, 1);
        let head_start = f32::from(settings.head_start);
        let (lo_minutes, hi_minutes) = range(DURATION, 60);
        let minutes = f32::from(settings.duration / 60);
        let names = |titles: &[&str]| titles.iter().map(|t| t.to_string()).collect();
        let settings_rows = [
            Row::slider(
                rows::HEAD_START,
                "Head start",
                (lo, hi, 1.0),
                head_start,
                "s",
            ),
            Row::slider(
                rows::DURATION,
                "Time to get away",
                (lo_minutes, hi_minutes, 1.0),
                minutes,
                "min",
            ),
            Row::toggle(rows::TRAFFIC, "Traffic", settings.traffic).enabled(!with_ai),
            Row::toggle(
                rows::RESETS,
                "Hunters can reset (R)",
                settings.hunters_reset,
            ),
            Row::note(
                rows::RESETS_NOTE,
                "A helicopter carries a hunter's car back to the road: it takes a while.",
            ),
            Row::choice(
                rows::CATCH,
                "The hunters",
                names(&Catch::ALL.map(Catch::title)),
                Catch::ALL
                    .iter()
                    .position(|&c| c == settings.catch)
                    .unwrap_or(0),
            ),
            race::cars_row(
                rows::CARS,
                "Cars",
                "Player cars",
                settings.cars,
                viewer.catalogue,
            ),
            race::weather_row(rows::WEATHER, settings.weather),
        ];
        for row in settings_rows {
            let traffic = row.id == rows::TRAFFIC;
            let enabled = row.enabled && hosting;
            list.push(row.enabled(enabled));
            if traffic && with_ai {
                let text = "Traffic is off with AI drivers.";
                list.push(Row::note(rows::NO_TRAFFIC, text));
            } else if traffic && settings.traffic {
                let text = "Adding an AI driver turns it off.";
                list.push(Row::note(rows::NO_TRAFFIC, text));
            }
        }
        if settings.cars != Cars::Own {
            list.push(Row::note(
                rows::LENT,
                "Everyone is lent this car for the hunt: stock, full and on fresh tires. \
                 Your own comes back afterwards as it was.",
            ));
        }
        if !hosting {
            list.push(Row::note(rows::WHO_SETS, format!("{host} sets these.")));
        }
        let title = format!("{} ({})", event.name, event.kind.title());
        Some(Menu::new(menus::LOBBY, title, menus::WIDTH, list))
    }

    /// Rows for the central menu while it runs: what it is.
    pub fn central(viewer: &Viewer) -> Vec<Row> {
        let round = viewer.round;
        let title = Row::section(menus::rows::RULES, round.game.title());
        if round.running() {
            vec![title]
        } else {
            Vec::new()
        }
    }

    /// What `player`'s act in the lobby asks: start, make someone the hunted, or the
    /// settings changed (the server checks it's the host's to do).
    pub fn act(
        round: &Round,
        _player: PlayerId,
        act: &MenuAct,
        catalogue: &crate::catalogue::Shared,
    ) -> Option<Action> {
        use super::Catch;
        use crate::events::round::Game;
        use menus::{player_row, rows};
        if act.menu != menus::LOBBY {
            return None;
        }
        let mut settings = round.hunt()?.clone();
        match (act.row, act.act) {
            (rows::START, Act::Press) => return Some(Action::Start),
            (rows::HEAD_START, Act::Slide(value)) => settings.head_start = value.round() as u16,
            (rows::DURATION, Act::Slide(value)) => settings.duration = value.round() as u16 * 60,
            (rows::TRAFFIC, Act::Toggle(on)) => settings.traffic = on,
            (rows::RESETS, Act::Toggle(on)) => settings.hunters_reset = on,
            (rows::CATCH, Act::Choose(i)) => settings.catch = *Catch::ALL.get(usize::from(i))?,
            (rows::CARS, Act::Choose(i)) => settings.cars = race::cars_chosen(i),
            (rows::WEATHER, Act::Choose(i)) => settings.weather = race::weather_chosen(i)?,
            (row, act) => {
                let other = (round.players.iter()).find(|&&p| player_row(p) == row);
                if let (Some(&other), Act::Press) = (other, act) {
                    return Some(Action::Host(other));
                }
                let (cars, count) = (settings.cars, settings.ai.len());
                let slot = usize::from(row.wrapping_sub(rows::AI_PARTS));
                if slot < count && act == Act::Press {
                    settings.hunted = Some(Entrant::Ai(slot as u8));
                } else {
                    race::ai_cars_act((row, act), rows::ADD_AI, &mut settings.ai, cars, catalogue)?;
                    if let Some(race::AiAct::Remove(slot)) = race::ai_act(row, act, count) {
                        settings.removed_ai(slot);
                    }
                }
            }
        }
        Some(Action::Game(Game::Hunt(settings)))
    }

    // The rules, the bar and the sounds.

    /// What the round changes about playing: while it runs, in a world of its own, the
    /// hunters held for the head start.
    pub fn rules(viewer: &Viewer) -> Rules {
        let (Some(start), Some(settings)) = (viewer.start(), viewer.round.hunt()) else {
            return Rules {
                leave: Some("Leave".into()),
                ..Rules::default()
            };
        };
        let hunting = start + f64::from(settings.head_start);
        Rules {
            held_until: (!hunted(viewer)).then_some(Time::server(hunting)),
            ghost_players: false,
            private: true,
            leave: Some("Leave the hunt".into()),
        }
    }

    /// Whether the view is the hunted's.
    fn hunted(viewer: &Viewer) -> bool {
        viewer.round.hunted() == Some(viewer.player)
    }

    /// The bar's colours (as egui's yellow, red and light green).
    const YELLOW: Rgba = Rgba::rgb(255, 255, 0);
    const RED: Rgba = Rgba::rgb(255, 0, 0);
    const LIGHT_GREEN: Rgba = Rgba::rgb(144, 238, 144);
    /// The bar's text size.
    const SIZE: f32 = 18.0;
    /// The nearest hunter's distance is shown red and yellow within these (m), rounded to
    /// 5 m under 100 m, else to 10 m (the map's places are a second old, carried on).
    const HUNTER_CLOSE: f32 = 50.0;
    const HUNTER_NEAR: f32 = 200.0;
    /// The hunted's distance (to a hunter) is rounded to 5 m under 100 m, to 10 m under a
    /// kilometre, then to 100 m (shown in km).
    const HUNTED_STEPS: [(f32, f32); 3] = [(100.0, 5.0), (1000.0, 10.0), (f32::MAX, 100.0)];

    /// The bar while it runs: who's hunted, the head start or the time left,
    /// the nearest hunter (to the hunted) or where the hunted is (to a hunter: an arrow
    /// and how far), and the hunted too slow.
    pub fn hud(viewer: &Viewer) -> Vec<HudLine> {
        use crate::events::round::{Phase, Play};
        let (
            Phase::Running {
                start,
                play: Play::Hunt { slow },
            },
            Some(settings),
        ) = (&viewer.round.phase, viewer.round.hunt())
        else {
            return Vec::new();
        };
        let white = Rgba::WHITE;
        let Some(prey) = viewer.round.hunted() else {
            return Vec::new();
        };
        let hunted = hunted(viewer);
        let name = race::marked(viewer.name(prey), viewer.bots.contains(&prey));
        let hunting = Time::server(start + f64::from(settings.head_start));
        let end = Time::server(hunting.at + f64::from(settings.duration));
        let mut lines = vec![if hunted {
            HudLine::text("You're hunted: get away!", white, SIZE)
        } else {
            HudLine::text(format!("Hunt {name}!"), white, SIZE)
        }];
        let (wait, color) = if hunted {
            ("The hunters go in ", white)
        } else {
            ("You go in ", YELLOW)
        };
        let head_start = HudLine::new(vec![
            Piece::text(wait, color, SIZE),
            Piece::timer(hunting, true, TimerFormat::Seconds, color, SIZE),
            Piece::text(" s", color, SIZE),
        ]);
        if viewer.now < hunting.at {
            lines.push(head_start.until(hunting));
        }
        lines.push(
            HudLine::new(vec![
                Piece::timer(end, true, TimerFormat::Minutes, white, SIZE),
                Piece::text(" left", white, SIZE),
            ])
            .from(hunting),
        );
        let hunters: Vec<PlayerId> = (viewer.round.players.iter())
            .copied()
            .filter(|&p| p != prey)
            .collect();
        if hunted && !hunters.is_empty() {
            let distance = PieceKind::Distance {
                to: Target::NearestOf(hunters),
                steps: vec![(100.0, 5.0), (f32::MAX, 10.0)],
                colors: vec![(HUNTER_CLOSE, RED), (HUNTER_NEAR, YELLOW)],
            };
            lines.push(HudLine::new(vec![
                Piece::text("Nearest hunter: ", white, SIZE),
                Piece::new(distance, white, SIZE),
            ]));
        }
        if !hunted {
            // Where the hunted is (the map's place, which the server sends everyone in a
            // round): an arrow from our car's heading and how far.
            let to = Target::NearestOf(vec![prey]);
            let distance = PieceKind::Distance {
                to: to.clone(),
                steps: HUNTED_STEPS.to_vec(),
                colors: Vec::new(),
            };
            lines.push(HudLine::new(vec![
                Piece::new(PieceKind::Arrow { to }, YELLOW, SIZE),
                Piece::text(format!(" {name} "), white, SIZE),
                Piece::new(distance, YELLOW, SIZE),
            ]));
        }
        if let Some(since) = slow {
            let caught = Time::server(since + super::CAUGHT_TIME);
            let (text, color) = if hunted {
                ("Too slow! Caught in ".to_string(), RED)
            } else {
                (format!("{name} is slow: caught in "), LIGHT_GREEN)
            };
            lines.push(HudLine::new(vec![
                Piece::text(text, color, SIZE),
                Piece::timer(caught, true, TimerFormat::Seconds, color, SIZE),
                Piece::text(" s", color, SIZE),
            ]));
        }
        lines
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

#[cfg(test)]
mod bar_tests {
    use std::collections::HashMap;

    use super::Settings;
    use super::shown::hud;
    use crate::events::round::{Game, Phase, Play, Round};
    use crate::events::view::PieceKind;
    use crate::events::views::viewing;

    /// The bar as the hunted and a hunter see it: who's hunted, the head start counted
    /// down (the hunters' yellow), then the time left; the nearest hunter to the hunted,
    /// the way to the hunted and how far to a hunter;
    /// the hunted too slow.
    #[test]
    fn the_bar_says_who_hunts_whom() {
        let events = crate::events::parse("hunt 0 0 0 Hunt").unwrap();
        let catalogue = crate::catalogue::builtin();
        let names = HashMap::from([(1, "Anna".to_string()), (2, "Ben".to_string())]);
        let mut round = Round {
            event: 0,
            players: vec![1, 2],
            host: 1,
            game: Game::Hunt(Settings::default()),
            // (The view is built at 0 s: 5 s into the 10 s head start.)
            phase: Phase::Running {
                start: -5.0,
                play: Play::Hunt { slow: None },
            },
            best: Vec::new(),
            grid: Vec::new(),
            ai_room: 0,
            preparing: false,
        };
        let bar = |round: &Round, player, t: f64| {
            let lines = viewing(round, player, &events, &names, &catalogue, hud);
            (lines.iter())
                .filter_map(|line| line.text_at(t))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            bar(&round, 1, 0.0),
            [
                "You're hunted: get away!",
                "The hunters go in 5 s",
                "Nearest hunter: ? m",
            ]
        );
        assert_eq!(
            bar(&round, 2, 4.2),
            ["Hunt Anna!", "You go in 1 s", " Anna ? m"]
        );
        // A hunter has an arrow to the hunted and how far.
        let lines = viewing(&round, 2, &events, &names, &catalogue, hud);
        let to_anna = |kind: &PieceKind| match kind {
            PieceKind::Arrow { to } | PieceKind::Distance { to, .. } => {
                *to == crate::events::view::Target::NearestOf(vec![1])
            }
            _ => false,
        };
        assert!(to_anna(&lines[3].pieces[0].kind) && to_anna(&lines[3].pieces[2].kind));
        assert_eq!(bar(&round, 2, 65.5)[1], "8:59 left");
        let lines = viewing(&round, 1, &events, &names, &catalogue, hud);
        assert!(matches!(
            &lines[3].pieces[1].kind,
            PieceKind::Distance { to: crate::events::view::Target::NearestOf(hunters), .. }
                if *hunters == [2]
        ));
        let Phase::Running { play, .. } = &mut round.phase else {
            unreachable!()
        };
        *play = Play::Hunt { slow: Some(20.0) };
        assert_eq!(bar(&round, 1, 23.5)[3], "Too slow! Caught in 7 s");
        assert_eq!(bar(&round, 2, 23.5)[3], "Anna is slow: caught in 7 s");
    }
}
