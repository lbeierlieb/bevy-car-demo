//! Infected: its rules, the host's settings, the area it's fenced in to, and how a round
//! of it ended (the round itself, who's in and how it stands, is `round`'s).
//!
//! A round starts as a lobby at the event's marker: the first one in is the host and sets
//! the options. Running, it's in a realm of its own: everyone starts by the marker, nobody
//! held, and spreads out; after the spread time the server infects one player at random
//! (`pick`). An infected car touching a clean one (the server's own contact) infects it.
//! The clean ones win when the time is up, the infected once nobody is clean. The round is
//! fenced in to the event's area (`Area`): road-works barriers along its outline, solid
//! for the players' cars; R and a car that got out anyway go to a road spot inside.
//!
//! The host can add AI cars (`Settings::ai`), players like the others once it runs: how they
//! play is `ai::infected`'s.

use bevy::math::Vec2;

use super::barriers::Barrier;
use crate::maths;
use crate::net::protocol::PlayerId;
use crate::terrain::Terrain;
use crate::terrain::lots::LOT_IN;

/// What the host can set the spread time and the time after it to (s).
pub const SPREAD: (u16, u16) = (10, 300);
pub const DURATION: (u16, u16) = (60, 1800);
/// The bar says who infected whom for this long (s).
pub const NEWS: f64 = 5.0;

/// Which cars are driven: everyone their own, or everyone lent a stock car of one trim
/// (a race's choice).
pub use super::race::Cars;
use super::race::{AiDriver, clamp_ai};

/// The most AI cars in a round.
pub const MOST_AI: usize = 7;
/// The first start spots are this far from each other (m), as many as there are so: a car gets out
/// from between others.
const APART: f32 = 8.5;

/// What the host sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// How long everyone spreads out before one is infected (s).
    pub spread: u16,
    /// How long the clean ones have to stay clean, from the first infection (s).
    pub duration: u16,
    /// Whether there's traffic (a round's own: it drives through the fence). Not with AI cars.
    pub traffic: bool,
    /// Whether R calls the rescue helicopter (to a road inside the area; the time it takes
    /// is the penalty).
    pub resets: bool,
    pub cars: Cars,
    /// The round's weather: the world's as it comes, or a state held all through.
    pub weather: crate::weather::Source,
    /// The AI cars (a race's list: no difficulty here, user's decision).
    pub ai: Vec<AiDriver>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            spread: 30,
            duration: 300,
            traffic: false,
            resets: true,
            cars: Cars::Own,
            weather: crate::weather::Source::World,
            ai: Vec::new(),
        }
    }
}

impl Settings {
    /// Within what can be set, at most `most` AI cars, theirs and the lent car among the
    /// catalogue's `trims` (`start`, the start car's, instead of one that isn't).
    pub fn clamped(mut self, most: usize, trims: usize, start: u16) -> Self {
        clamp_ai(&mut self.ai, &mut self.traffic, most);
        super::race::known_trims(&mut self.ai, &mut self.cars, trims, start);
        Self {
            spread: self.spread.clamp(SPREAD.0, SPREAD.1),
            duration: self.duration.clamp(DURATION.0, DURATION.1),
            ..self
        }
    }
}

/// A player infected: who (as they were called), by whom (none: the first, the server's
/// pick), and when (s, the server's clock).
#[derive(Clone, Debug, PartialEq)]
pub struct Infection {
    pub whom: PlayerId,
    pub name: String,
    pub by: Option<(PlayerId, String)>,
    pub at: f64,
}

/// How a round under way stands: the infections in order (none yet: still spreading).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spread {
    pub infections: Vec<Infection>,
}

impl Spread {
    pub fn infected(&self, player: PlayerId) -> bool {
        self.infections.iter().any(|i| i.whom == player)
    }

    /// When the first one was infected (s), if one is.
    pub fn picked(&self) -> Option<f64> {
        self.infections.first().map(|i| i.at)
    }

    /// Of `players`, the infected ones and the clean ones.
    pub fn split(&self, players: &[PlayerId]) -> (Vec<PlayerId>, Vec<PlayerId>) {
        players.iter().partition(|&&p| self.infected(p))
    }
}

/// Which of `players` the server infects first, by `seed` (the round's start).
pub fn pick(players: &[PlayerId], seed: u64) -> Option<PlayerId> {
    let n = players.len() as u64;
    (n > 0).then(|| players[(maths::splitmix(seed) % n) as usize])
}

/// How a round ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Ending {
    /// The time was up: the clean ones won.
    TimeUp,
    /// Nobody was clean any more: the infected won.
    AllInfected,
    /// Every infected player left: the clean ones won.
    InfectedLeft,
    /// Fewer than two were left (before anyone was infected), or only AI cars were.
    TooFew,
}

/// The last round's end, as shown in the lobby afterwards.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub ending: Ending,
    /// Who stayed clean (as they were called).
    pub clean: Vec<String>,
    /// The last infection: who, by whom, how long after the first (s).
    pub last: Option<(String, String, f32)>,
    /// Who infected the most, and how many, if anyone infected anyone.
    pub most: Option<(String, usize)>,
}

impl Outcome {
    /// How `spread` ended, with these players still in (`name`: what they're called).
    pub fn of(
        ending: Ending,
        spread: &Spread,
        players: &[PlayerId],
        name: impl Fn(PlayerId) -> String,
    ) -> Self {
        let clean = (players.iter())
            .filter(|&&p| !spread.infected(p))
            .map(|&p| name(p))
            .collect();
        let first = spread.picked().unwrap_or_default();
        let last = (spread.infections.last()).and_then(|i| {
            Some((
                i.name.clone(),
                i.by.as_ref()?.1.clone(),
                (i.at - first) as f32,
            ))
        });
        let mut counts: Vec<(String, usize)> = Vec::new();
        for (_, by) in spread.infections.iter().filter_map(|i| i.by.as_ref()) {
            match counts.iter_mut().find(|(name, _)| name == by) {
                Some((_, n)) => *n += 1,
                None => counts.push((by.clone(), 1)),
            }
        }
        // (The first to get there, on a tie.)
        let most = counts.into_iter().rev().max_by_key(|(_, n)| *n);
        Self {
            ending,
            clean,
            last,
            most,
        }
    }

    /// For people.
    pub fn text(&self) -> String {
        let names = |names: &[String]| match names {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        };
        let time = |after: f32| {
            let after = after.max(0.0) as u32;
            format!("{}:{:02}", after / 60, after % 60)
        };
        let stayed = |clean: &[String]| match clean.len() {
            0 => "nobody stayed clean".to_string(),
            1 => format!("{} stayed clean", names(clean)),
            _ => format!("{} stayed clean", names(clean)),
        };
        let mut text = match self.ending {
            Ending::TimeUp => format!("Time's up: {}", stayed(&self.clean)),
            Ending::AllInfected => match &self.last {
                Some((whom, by, after)) => format!(
                    "Everyone was infected after {}: {by} caught {whom} last",
                    time(*after)
                ),
                None => "Everyone was infected".to_string(),
            },
            Ending::InfectedLeft => format!("The infected left: {}", stayed(&self.clean)),
            Ending::TooFew => "Too few players were left: it's over".to_string(),
        };
        if let Some((name, n)) = &self.most {
            let s = if *n == 1 { "" } else { "s" };
            text.push_str(&format!(". {name} infected the most ({n} player{s})"));
        }
        text
    }
}

/// The fence's barriers are at most this long (m; the boards run straight between their
/// ends' ground) and overlap their neighbours by this much (m).
pub const PIECE: f32 = 8.0;
const OVERLAP: f32 = 0.5;
/// Once on the map, a barrier whose boards (straight between its ends' ground) are
/// farther than this off the ground between (m) is split in two, down to this long (m).
const FIT: f32 = 0.3;
const SHORTEST: f32 = 1.5;
/// R and a car out of the area go to road spots at least this far inside the outline (m),
/// found this far apart along the roads (m).
pub const SPOT_IN: f32 = 15.0;
const SPOT_EVERY: f32 = 25.0;
/// Where the ground under a car there is as even as a low one needs (`level`): its wheels so far
/// before and behind its middle, its ends so far (m), nothing between or beyond the wheels higher
/// than so much over the line through them (m). In a hollow it'd hang on its nose and tail.
const WHEELS_AT: f32 = 1.2;
const ENDS_AT: f32 = 2.4;
const HANGS: f32 = 0.08;
/// The most points in an outline.
pub const MOST_POINTS: usize = 256;

/// The area a round is fenced in to: its outline (map x, z, in order, closing back to the
/// first), the fence along it, and once on the map (`resolve`) road spots inside and where the
/// cars start.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub outline: Vec<Vec2>,
    pub fence: Vec<Barrier>,
    pub spots: Vec<(Vec2, f32)>,
    /// On the marker's parking lot (`lot_spots`): those with room about them first (`APART`), the
    /// nearest it first.
    pub starts: Vec<(Vec2, f32)>,
}

/// Whether a low car put at `at` facing `yaw` stands on its wheels (`HANGS`).
fn level(terrain: &Terrain, at: Vec2, yaw: f32) -> bool {
    let forward = Vec2::new(-crate::maths::sin(yaw), -crate::maths::cos(yaw));
    [-0.8, 0.0, 0.8].into_iter().all(|side| {
        let height = |along: f32| {
            let p = at + forward * along + forward.perp() * side;
            terrain.ground(p.x, p.y, f32::INFINITY).height
        };
        let (rear, front) = (height(-WHEELS_AT), height(WHEELS_AT));
        (-8..=8).all(|i| {
            let along = i as f32 * ENDS_AT / 8.0;
            let line = rear + (front - rear) * (along + WHEELS_AT) / (2.0 * WHEELS_AT);
            height(along) - line <= HANGS
        })
    })
}

/// `spots`, those `APART` from all before them first.
fn apart(spots: Vec<(Vec2, f32)>) -> Vec<(Vec2, f32)> {
    let mut first: Vec<(Vec2, f32)> = Vec::new();
    let mut rest = Vec::new();
    for spot in spots {
        if first.iter().all(|(p, _)| p.distance(spot.0) >= APART) {
            first.push(spot);
        } else {
            rest.push(spot);
        }
    }
    first.extend(rest);
    first
}

impl Area {
    /// The most players of a round: as many as start on the lot (any number before the area's on a
    /// map).
    pub fn places(&self) -> usize {
        if self.starts.is_empty() {
            usize::MAX
        } else {
            self.starts.len()
        }
    }

    /// How many AI cars may be in a round with so many players: all but the players start on the
    /// lot.
    pub fn ai_places(&self, players: usize) -> usize {
        MOST_AI.min(self.starts.len().saturating_sub(players))
    }

    /// The area within `outline`, or what's wrong with it.
    pub fn new(outline: Vec<Vec2>) -> Result<Self, String> {
        let n = outline.len();
        if n < 3 {
            return Err("an area needs three points at least".into());
        }
        if n > MOST_POINTS {
            return Err(format!("an area has {MOST_POINTS} points at most"));
        }
        let edge = |i: usize| (outline[i], outline[(i + 1) % n]);
        if (0..n).any(|i| edge(i).0.distance(edge(i).1) < 1.0) {
            return Err("two of the area's points in a row are the same".into());
        }
        for i in 0..n {
            for j in i + 1..n {
                // (Neighbours share a point.)
                if j == i + 1 || (i == 0 && j == n - 1) {
                    continue;
                }
                if crosses(edge(i), edge(j)) {
                    let (a, b) = (edge(i).0, edge(j).0);
                    return Err(format!(
                        "the area's outline crosses itself (from {:.0} {:.0} and from {:.0} {:.0})",
                        a.x, a.y, b.x, b.y
                    ));
                }
            }
        }
        let fence = fence(&outline);
        Ok(Self {
            outline,
            fence,
            spots: Vec::new(),
            starts: Vec::new(),
        })
    }

    /// The outline's sides.
    fn edges(&self) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        let n = self.outline.len();
        (0..n).map(move |i| (self.outline[i], self.outline[(i + 1) % n]))
    }

    pub fn contains(&self, p: Vec2) -> bool {
        let mut inside = false;
        for (a, b) in self.edges() {
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
        inside
    }

    /// How far inside the outline `p` is (m; negative outside).
    pub fn depth(&self, p: Vec2) -> f32 {
        let distance = (self.edges())
            .map(|(a, b)| {
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
                p.distance(a + ab * t)
            })
            .fold(f32::INFINITY, f32::min);
        if self.contains(p) {
            distance
        } else {
            -distance
        }
    }

    /// Puts the area on the map: the fence's barriers split where the ground under them
    /// isn't even enough (`fit`), and the road spots inside found (`SPOT_IN` in at least,
    /// `SPOT_EVERY` apart along the roads for cars, in their right-hand lane) and the start
    /// spots; or says what's wrong: the marker at `marker` outside or not on a parking lot with
    /// room for cars inside, no road inside.
    pub fn resolve(&mut self, terrain: &Terrain, marker: Vec2) -> Result<(), String> {
        self.fence = fit(&fence(&self.outline), terrain);
        if self.depth(marker) < SPOT_IN {
            return Err(format!(
                "the marker has to be {SPOT_IN:.0} m inside the area at least"
            ));
        }
        if terrain.lot_at(marker).is_none() {
            return Err("the marker has to be on a parking lot: rounds start on it".into());
        }
        // (Parked cars take none: they keep off lots.)
        self.starts = apart(self.lot_spots(terrain, marker));
        if self.starts.is_empty() {
            return Err("no room for a car on the marker's parking lot inside the area".into());
        }
        self.spots.clear();
        for road in terrain.roads.iter().filter(|road| road.for_cars()) {
            let mut left = 0.0;
            for pair in road.points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let length = a.distance(b);
                if length < 1e-3 {
                    continue;
                }
                let along = (b - a) / length;
                while left <= length {
                    let p = a + along * left;
                    if self.depth(p) >= SPOT_IN
                        && let Some((at, yaw)) = terrain.drive_spot(p, along)
                        && self.depth(at) >= SPOT_IN
                        && level(terrain, at, yaw)
                    {
                        self.spots.push((at, yaw));
                    }
                    left += SPOT_EVERY;
                }
                left -= length;
            }
        }
        if self.spots.is_empty() {
            return Err("no road for cars inside the area, level enough for a low one".into());
        }
        Ok(())
    }

    /// The road spot inside nearest `p`, if there's one.
    pub fn nearest_spot(&self, p: Vec2) -> Option<(Vec2, f32)> {
        (self.spots.iter().copied()).min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
    }

    /// The start spots on the parking lot the marker at `at` is on (none if it's on
    /// none): `Terrain::lot_spots`, inside the area by `LOT_IN` too, the nearest the
    /// marker first.
    pub fn lot_spots(&self, terrain: &Terrain, at: Vec2) -> Vec<(Vec2, f32)> {
        let Some(lot) = terrain.lot_at(at) else {
            return Vec::new();
        };
        terrain.lot_spots(lot, at, |p| self.depth(p) >= LOT_IN)
    }

    /// The outline closed, for a line on the map.
    pub fn closed(&self) -> Vec<Vec2> {
        let mut points = self.outline.clone();
        points.push(self.outline[0]);
        points
    }
}

/// Whether two segments cross (touching at an end counts).
fn crosses((a, b): (Vec2, Vec2), (c, d): (Vec2, Vec2)) -> bool {
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    d1 * d2 <= 0.0 && d3 * d4 <= 0.0 && (d1 != 0.0 || d2 != 0.0 || d3 != 0.0 || d4 != 0.0)
}

/// Road-works barriers along `outline` (closed), each at most `PIECE` long and
/// overlapping the next by `OVERLAP`, so there's no gap between them.
fn fence(outline: &[Vec2]) -> Vec<Barrier> {
    let n = outline.len();
    let mut fence = Vec::new();
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        let length = a.distance(b);
        let pieces = (length / PIECE).ceil().max(1.0) as usize;
        let along = (b - a) / length;
        // (A barrier spans across its `out`.)
        let out = Vec2::new(along.y, -along.x);
        for k in 0..pieces {
            let middle = (k as f32 + 0.5) / pieces as f32;
            fence.push(Barrier {
                at: a + (b - a) * middle,
                out,
                width: length / pieces as f32 + OVERLAP,
            });
        }
    }
    fence
}

/// How far `barrier`'s boards are off the ground under them, at most (m).
fn off_ground(barrier: &Barrier, terrain: &Terrain) -> f32 {
    let ground = |p: Vec2| terrain.ground(p.x, p.y, f32::INFINITY).height;
    let side = barrier.out.perp() * barrier.width / 2.0;
    let (from, to) = (barrier.at - side, barrier.at + side);
    let (left, right) = (ground(from), ground(to));
    (1..16)
        .map(|k| {
            let t = k as f32 / 16.0;
            (left + (right - left) * t - ground(from.lerp(to, t))).abs()
        })
        .fold(0.0, f32::max)
}

/// `fence` with each barrier farther than `FIT` off the ground split in halves (each
/// overlapping the other) until it's near enough or `SHORTEST`.
fn fit(fence: &[Barrier], terrain: &Terrain) -> Vec<Barrier> {
    let mut fitted = Vec::new();
    let mut todo: Vec<Barrier> = fence.iter().rev().copied().collect();
    while let Some(barrier) = todo.pop() {
        let span = barrier.width - OVERLAP;
        if span / 2.0 < SHORTEST || off_ground(&barrier, terrain) <= FIT {
            fitted.push(barrier);
            continue;
        }
        let across = barrier.out.perp();
        for side in [1.0, -1.0] {
            todo.push(Barrier {
                at: barrier.at + across * side * span / 4.0,
                width: span / 2.0 + OVERLAP,
                ..barrier
            });
        }
    }
    fitted
}

/// What a player in a round of Infected is shown (the server's: see `views`), a part each.
pub mod shown {
    use super::{INFECTED_COLOR, Spread};
    use crate::events::race::shown::menus as race;
    use crate::events::round::{Action, Phase, Play, Round};
    use crate::events::view::*;
    use crate::events::views::Viewer;
    use crate::net::protocol::PlayerId;

    /// The lobby's menu id, its width, and its rows' ids (each player's is `race`'s
    /// `player_row`, each AI car's its `ai_rows`).
    pub mod menus {
        pub const LOBBY: u16 = 1;
        pub const WIDTH: f32 = 440.0;

        pub mod rows {
            pub const LAST: u16 = 1;
            pub const WAITING: u16 = 2;
            pub const START: u16 = 3;
            pub const RULE: u16 = 4;
            pub const PLAYERS: u16 = 5;
            pub const RULES: u16 = 6;
            pub const SPREAD: u16 = 10;
            pub const DURATION: u16 = 11;
            pub const TRAFFIC: u16 = 12;
            pub const RESETS: u16 = 13;
            pub const RESETS_NOTE: u16 = 14;
            pub const CARS: u16 = 15;
            pub const WHO_SETS: u16 = 16;
            pub const LENT: u16 = 17;
            pub const WEATHER: u16 = 18;
            pub const AI: u16 = 19;
            pub const ADD_AI: u16 = 20;
            pub const NO_AI: u16 = 21;
            pub const NO_TRAFFIC: u16 = 22;
        }
    }

    /// The fence's object ids: from here, one per barrier.
    pub const FENCE_IDS: u16 = 1000;

    /// The rule, for people.
    pub const RULE: &str = "Everyone starts here and spreads out. When the spread time is \
                            up, one player is infected at random. An infected car touching a \
                            clean one infects it. Stay clean until the time is up! The round \
                            is fenced in.";

    /// How the round under way stands, with its start (s).
    fn running<'a>(viewer: &Viewer<'a>) -> Option<(f64, &'a Spread)> {
        match &viewer.round.phase {
            Phase::Running {
                start,
                play: Play::Infected(spread),
            } => Some((*start, spread)),
            _ => None,
        }
    }

    // The menus: the window, the central menu's rows, and acts on them.

    /// The window: the lobby (with how the last round ended), the host's to set.
    pub fn menu(viewer: &Viewer) -> Option<Menu> {
        use super::{Cars, DURATION, SPREAD};
        use menus::rows;
        let round = viewer.round;
        let Phase::Lobby { last } = &round.phase else {
            return None;
        };
        let settings = round.infected()?;
        let event = viewer.event()?;
        let called = |player: PlayerId| race::called(viewer, player);
        let host = called(round.host);
        let hosting = viewer.hosting();
        let mut list = Vec::new();
        if let Some(last) = last {
            list.push(Row::section(rows::LAST, last.text()));
        }
        if !hosting {
            list.push(Row::note(
                rows::WAITING,
                format!("Waiting for {host} to start."),
            ));
        } else if round.players.len() + settings.ai.len() < 2 {
            let text = "Waiting for another player: anyone stopping on the marker joins, or add \
                        an AI driver.";
            list.push(Row::note(rows::WAITING, text));
        } else if settings.ai.len() > usize::from(round.ai_room) {
            list.push(Row::warning(
                rows::WAITING,
                format!(
                    "Other rounds have the server's AI drivers: it takes {} now. Remove some, \
                     or wait for a round to end.",
                    round.ai_room
                ),
            ));
        } else if round.preparing {
            list.push(Row::note(rows::WAITING, "Preparing the cars…"));
        } else {
            list.push(Row::button(rows::START, "Start"));
        }
        list.push(Row::button(LEAVE, "Leave"));
        list.push(Row::note(rows::RULE, RULE));
        list.push(Row::section(rows::PLAYERS, "Players"));
        for &player in &round.players {
            let role = if player == round.host { "host" } else { "" };
            list.push(Row::info(race::player_row(player), called(player), role));
        }
        for (slot, &driver) in settings.ai.iter().enumerate() {
            let label = race::marked(&crate::events::ai::name(slot), true);
            let rows = race::ai_rows(slot, driver, label, viewer.catalogue);
            list.extend(rows.map(|row| row.enabled(hosting)));
        }
        let most = (event.area.as_ref()).map_or(0, |area| area.ai_places(round.players.len()));
        let why_not = (settings.ai.len() >= most)
            .then(|| format!("{most} AI drivers at most."))
            .or_else(|| race::why_no_more(&settings.ai, settings.traffic, round));
        list.extend(
            race::add_ai_rows((rows::ADD_AI, rows::NO_AI), why_not)
                .into_iter()
                .map(|row| {
                    let enabled = row.enabled && hosting;
                    row.enabled(enabled)
                }),
        );
        list.push(Row::section(rows::RULES, "Rules"));
        let range = |(lo, hi): (u16, u16), per: u16| (f32::from(lo / per), f32::from(hi / per));
        let (lo, hi) = range(SPREAD, 1);
        let (lo_minutes, hi_minutes) = range(DURATION, 60);
        // (AI drivers and traffic are either-or, as in races.)
        let with_ai = !settings.ai.is_empty();
        let settings_rows = [
            Row::slider(
                rows::SPREAD,
                "Spread time",
                (lo, hi, 5.0),
                f32::from(settings.spread),
                "s",
            ),
            Row::slider(
                rows::DURATION,
                "Time to stay clean",
                (lo_minutes, hi_minutes, 1.0),
                f32::from(settings.duration / 60),
                "min",
            ),
            Row::toggle(rows::TRAFFIC, "Traffic", settings.traffic).enabled(!with_ai),
            Row::toggle(rows::RESETS, "Reset (R)", settings.resets),
            Row::note(
                rows::RESETS_NOTE,
                "A helicopter carries the car to a road inside the fence: it takes a while.",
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
                list.push(Row::note(rows::NO_TRAFFIC, "Not with AI drivers."));
            }
        }
        if settings.cars != Cars::Own {
            list.push(Row::note(
                rows::LENT,
                "Everyone is lent this car for the round: stock, full and on fresh tires. \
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
        if round.running() {
            vec![Row::section(menus::rows::RULES, round.game.title())]
        } else {
            Vec::new()
        }
    }

    /// What `player`'s act in the lobby asks: start, or the settings changed (the server
    /// checks it's the host's to do).
    pub fn act(
        round: &Round,
        _player: PlayerId,
        act: &MenuAct,
        catalogue: &crate::catalogue::Shared,
    ) -> Option<Action> {
        use crate::events::round::Game;
        use menus::rows;
        if act.menu != menus::LOBBY {
            return None;
        }
        let mut settings = round.infected()?.clone();
        match (act.row, act.act) {
            (rows::START, Act::Press) => return Some(Action::Start),
            (rows::SPREAD, Act::Slide(value)) => settings.spread = value.round() as u16,
            (rows::DURATION, Act::Slide(value)) => settings.duration = value.round() as u16 * 60,
            (rows::TRAFFIC, Act::Toggle(on)) => settings.traffic = on,
            (rows::RESETS, Act::Toggle(on)) => settings.resets = on,
            (rows::CARS, Act::Choose(i)) => settings.cars = race::cars_chosen(i),
            (rows::WEATHER, Act::Choose(i)) => settings.weather = race::weather_chosen(i)?,
            (rows::ADD_AI, Act::Press) => settings.ai.push(crate::events::race::AiDriver {
                trim: (settings.cars).new_ai_trim(crate::events::ai::start_trim(catalogue)),
            }),
            (row, act) => match race::ai_act(row, act, settings.ai.len())? {
                race::AiAct::Drives(slot, trim) => settings.ai[slot].trim = trim,
                race::AiAct::Remove(slot) => {
                    settings.ai.remove(slot);
                }
            },
        }
        Some(Action::Game(Game::Infected(settings)))
    }

    // The rules, the bar and the sounds.

    /// What the round changes about playing: while it runs, in a world of its own, nobody
    /// held.
    pub fn rules(viewer: &Viewer) -> Rules {
        let leave = |what: &str| Some(what.to_string());
        if running(viewer).is_none() {
            return Rules {
                leave: leave("Leave"),
                ..Rules::default()
            };
        }
        Rules {
            held_until: None,
            ghost_players: false,
            private: true,
            leave: leave("Leave the round"),
        }
    }

    /// The bar's colours and text size.
    const YELLOW: Rgba = Rgba::rgb(255, 255, 0);
    const CLEAN: Rgba = super::CLEAN_COLOR;
    const SIZE: f32 = 18.0;
    /// The nearest infected car's distance is shown red and yellow within these (m),
    /// rounded to 5 m under 100 m, else to 10 m.
    const CLOSE: f32 = 50.0;
    const NEAR: f32 = 200.0;

    /// The bar while it runs: the spread time counted down, then who we are
    /// (infected or clean), how many are infected and the time left, the nearest infected
    /// car (or clean one, to the infected), and who infected whom just now.
    pub fn hud(viewer: &Viewer) -> Vec<HudLine> {
        let (Some((start, spread)), Some(settings)) = (running(viewer), viewer.round.infected())
        else {
            return Vec::new();
        };
        let white = Rgba::WHITE;
        let mut lines = Vec::new();
        let players = &viewer.round.players;
        let (infected, clean) = spread.split(players);
        match spread.picked() {
            None => {
                let pick = Time::server(start + f64::from(settings.spread));
                lines.push(HudLine::text("Spread out!", white, SIZE));
                lines.push(HudLine::new(vec![
                    Piece::text("Someone is infected in ", YELLOW, SIZE),
                    Piece::timer(pick, true, TimerFormat::Seconds, YELLOW, SIZE),
                    Piece::text(" s", YELLOW, SIZE),
                ]));
            }
            Some(picked) => {
                let end = Time::server(picked + f64::from(settings.duration));
                let ours = spread.infected(viewer.player);
                lines.push(if ours {
                    HudLine::text("You're infected: catch the others!", INFECTED_COLOR, SIZE)
                } else {
                    HudLine::text("Stay clean!", CLEAN, SIZE)
                });
                lines.push(HudLine::new(vec![
                    Piece::text(
                        format!("{} of {} infected, ", infected.len(), players.len()),
                        white,
                        SIZE,
                    ),
                    Piece::timer(end, true, TimerFormat::Minutes, white, SIZE),
                    Piece::text(" left", white, SIZE),
                ]));
                let (label, others) = if ours {
                    ("Nearest clean car: ", clean)
                } else {
                    ("Nearest infected: ", infected)
                };
                if !others.is_empty() {
                    let distance = PieceKind::Distance {
                        to: Target::NearestOf(others),
                        steps: vec![(100.0, 5.0), (f32::MAX, 10.0)],
                        colors: if ours {
                            Vec::new()
                        } else {
                            vec![(CLOSE, INFECTED_COLOR), (NEAR, YELLOW)]
                        },
                    };
                    lines.push(HudLine::new(vec![
                        Piece::text(label, white, SIZE),
                        Piece::new(distance, white, SIZE),
                    ]));
                }
            }
        }
        // Who infected whom just now.
        if let Some(news) = (spread.infections.last()).filter(|i| viewer.now < i.at + super::NEWS) {
            let you = |player: PlayerId, name: &str| {
                if player == viewer.player {
                    "you".to_string()
                } else {
                    name.to_string()
                }
            };
            let text = match &news.by {
                None if news.whom == viewer.player => "You're the first infected!".to_string(),
                None => format!("{} is the first infected!", news.name),
                Some((by, by_name)) => {
                    let by = you(*by, by_name);
                    let mut text = format!("{by} infected {}", you(news.whom, &news.name));
                    // (A sentence starts with a capital.)
                    if let Some(first) = text.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    text
                }
            };
            let until = Time::server(news.at + super::NEWS);
            lines.push(HudLine::text(text, YELLOW, SIZE).until(until));
        }
        lines
    }

    /// Sounds at their times: the last seconds of the spread counted, and the first
    /// infection.
    pub fn cues(viewer: &Viewer) -> Vec<Cue> {
        let (Some((start, _)), Some(settings)) = (running(viewer), viewer.round.infected()) else {
            return Vec::new();
        };
        let pick = start + f64::from(settings.spread);
        let mut cues: Vec<Cue> = (1..=3)
            .map(|s| Cue {
                at: Time::server(pick - f64::from(s)),
                sound: Sound::Count,
            })
            .collect();
        cues.push(Cue {
            at: Time::server(pick),
            sound: Sound::Go,
        });
        cues
    }

    // The world and the map.

    /// Things in the world (the round's realm): the fence.
    pub fn objects(viewer: &Viewer) -> Vec<Object> {
        let Some(area) = viewer.event().and_then(|event| event.area.as_ref()) else {
            return Vec::new();
        };
        if running(viewer).is_none() {
            return Vec::new();
        }
        (area.fence.iter().enumerate())
            .map(|(i, barrier)| Object {
                id: FENCE_IDS + i as u16,
                kind: ObjectKind::Barrier {
                    at: barrier.at,
                    out: barrier.out,
                    width: barrier.width,
                },
            })
            .collect()
    }

    /// The fence's colour on the map.
    const FENCE_ON_MAP: Rgba = Rgba::rgb(255, 120, 40);

    /// Marks on the map: the fence (in the lobby too), and while it runs, the infected
    /// cars and the clean ones.
    pub fn marks(viewer: &Viewer) -> Vec<MapMark> {
        let mut marks = Vec::new();
        if let Some(area) = viewer.event().and_then(|event| event.area.as_ref()) {
            marks.push(MapMark::Line {
                points: area.closed(),
                color: FENCE_ON_MAP,
                width: 3.0,
            });
        }
        if let Some((_, spread)) = running(viewer) {
            let (infected, clean) = spread.split(&viewer.round.players);
            marks.push(MapMark::Cars {
                players: infected,
                color: INFECTED_COLOR,
                legend: "Infected".into(),
            });
            marks.push(MapMark::Cars {
                players: clean,
                color: CLEAN,
                legend: "Clean".into(),
            });
        }
        marks
    }
}

/// The infected's colour and the clean ones' (name tags, the map, the bar).
pub const INFECTED_COLOR: super::view::Rgba = super::view::Rgba::rgb(255, 60, 40);
pub const CLEAN_COLOR: super::view::Rgba = super::view::Rgba::rgb(90, 230, 90);
/// What an infected car's paint is mixed with (its alpha: how much), seen by everyone.
pub const INFECTED_TINT: super::view::Rgba = super::view::Rgba::rgb(130, 200, 40).with_alpha(150);

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use bevy::math::Vec2;

    use super::shown::{hud, menu, menus};
    use super::*;
    use crate::events::round::{Game, Phase, Play, Round};
    use crate::events::view::{MapMark, ObjectKind};
    use crate::events::views::viewing;

    fn square(half: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(-half, -half),
            Vec2::new(half, -half),
            Vec2::new(half, half),
            Vec2::new(-half, half),
        ]
    }

    /// An outline is refused with fewer than three points, or crossing itself; inside
    /// and outside, and how deep.
    #[test]
    fn an_area_is_its_outline() {
        assert!(Area::new(square(50.0)[..2].to_vec()).is_err());
        let bow = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 100.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(0.0, 100.0),
        ];
        let why = Area::new(bow).unwrap_err();
        assert!(why.contains("crosses itself"), "{why}");
        let area = Area::new(square(50.0)).unwrap();
        assert!(area.contains(Vec2::ZERO));
        assert!(!area.contains(Vec2::new(60.0, 0.0)));
        assert!((area.depth(Vec2::new(40.0, 0.0)) - 10.0).abs() < 1e-4);
        assert!((area.depth(Vec2::new(60.0, 0.0)) + 10.0).abs() < 1e-4);
    }

    /// The fence runs all round the outline with no gap: every point of it is within the
    /// barriers' span, each barrier no longer than a piece and its overlap.
    #[test]
    fn the_fence_closes_the_area() {
        let outline = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(103.0, 7.0),
            Vec2::new(90.0, 80.0),
            Vec2::new(-20.0, 61.0),
        ];
        let area = Area::new(outline.clone()).unwrap();
        for barrier in &area.fence {
            assert!(barrier.width <= PIECE + OVERLAP + 1e-4);
            assert!((barrier.out.length() - 1.0).abs() < 1e-4);
        }
        let covered = |p: Vec2| {
            area.fence.iter().any(|b| {
                let across = b.out.perp();
                let d = p - b.at;
                d.dot(across).abs() <= b.width / 2.0 && d.dot(b.out).abs() < 0.01
            })
        };
        for (a, b) in area.edges() {
            for k in 0..=200 {
                let p = a.lerp(b, k as f32 / 200.0);
                assert!(covered(p), "a gap at {p}");
            }
        }
    }

    /// The pick is one of the players, and not always the same one.
    #[test]
    fn the_first_infected_is_picked_at_random() {
        let players = [3, 5, 8, 13];
        let picks: std::collections::HashSet<_> =
            (0..64).filter_map(|seed| pick(&players, seed)).collect();
        assert!(picks.iter().all(|p| players.contains(p)));
        assert_eq!(picks.len(), players.len());
        assert_eq!(pick(&[], 7), None);
    }

    fn infection(whom: PlayerId, name: &str, by: Option<(PlayerId, &str)>, at: f64) -> Infection {
        Infection {
            whom,
            name: name.into(),
            by: by.map(|(p, n)| (p, n.to_string())),
            at,
        }
    }

    /// How a round ended, in the lobby.
    #[test]
    fn the_outcome_says_who_won() {
        let names = HashMap::from([(1, "Anna"), (2, "Ben"), (3, "Cara"), (4, "Dan")]);
        let name = |p: PlayerId| names[&p].to_string();
        let spread = Spread {
            infections: vec![
                infection(2, "Ben", None, 30.0),
                infection(3, "Cara", Some((2, "Ben")), 50.0),
            ],
        };
        let up = Outcome::of(Ending::TimeUp, &spread, &[1, 2, 3, 4], name);
        assert_eq!(
            up.text(),
            "Time's up: Anna and Dan stayed clean. Ben infected the most (1 player)"
        );
        let mut all = spread.clone();
        all.infections
            .push(infection(1, "Anna", Some((3, "Cara")), 90.0));
        all.infections
            .push(infection(4, "Dan", Some((2, "Ben")), 222.0));
        let over = Outcome::of(Ending::AllInfected, &all, &[1, 2, 3, 4], name);
        assert_eq!(
            over.text(),
            "Everyone was infected after 3:12: Ben caught Dan last. Ben infected the most \
             (2 players)"
        );
        let early = Outcome::of(Ending::TooFew, &Spread::default(), &[1], name);
        assert_eq!(early.text(), "Too few players were left: it's over");
    }

    fn round(phase: Phase) -> Round {
        Round {
            event: 0,
            players: vec![1, 2, 3],
            host: 1,
            game: Game::Infected(Settings::default()),
            phase,
            best: Vec::new(),
            grid: Vec::new(),
            ai_room: 0,
            preparing: false,
        }
    }

    fn events() -> Vec<crate::events::Event> {
        crate::events::parse(
            "infected 0 0 0 Tag\n  area -100 -100\n  area 100 -100\n  area 100 100\n  area -100 100",
        )
        .unwrap()
    }

    /// The bar while it spreads (the pick counted down), then as an infected and a clean
    /// player see it, with who infected whom for a moment.
    #[test]
    fn the_bar_says_who_is_infected() {
        let events = events();
        let catalogue = crate::catalogue::builtin();
        let names = HashMap::from([
            (1, "Anna".to_string()),
            (2, "Ben".to_string()),
            (3, "Cara".to_string()),
        ]);
        let bar = |round: &Round, player, t: f64| {
            let lines = viewing(round, player, &events, &names, &catalogue, hud);
            (lines.iter())
                .filter_map(|line| line.text_at(t))
                .collect::<Vec<_>>()
        };
        // (The view is built at 0 s: 10 s into the 30 s spread.)
        let spreading = round(Phase::Running {
            start: -10.0,
            play: Play::Infected(Spread::default()),
        });
        assert_eq!(
            bar(&spreading, 2, 0.0),
            ["Spread out!", "Someone is infected in 20 s",]
        );
        let caught = round(Phase::Running {
            start: -40.0,
            play: Play::Infected(Spread {
                infections: vec![
                    infection(2, "Ben", None, -10.0),
                    infection(3, "Cara", Some((2, "Ben")), -1.0),
                ],
            }),
        });
        assert_eq!(
            bar(&caught, 2, 0.0),
            [
                "You're infected: catch the others!",
                "2 of 3 infected, 4:50 left",
                "Nearest clean car: ? m",
                "You infected Cara",
            ]
        );
        assert_eq!(
            bar(&caught, 1, 0.0),
            [
                "Stay clean!",
                "2 of 3 infected, 4:50 left",
                "Nearest infected: ? m",
                "Ben infected Cara",
            ]
        );
        // The news goes once it's old.
        assert_eq!(bar(&caught, 1, 4.5).len(), 3);
    }

    /// The lobby shows the area on the map; running, the fence is in the world and the
    /// infected and clean cars are on the map.
    #[test]
    fn the_fence_is_shown_while_it_runs() {
        let events = events();
        let catalogue = crate::catalogue::builtin();
        let names = HashMap::new();
        let lobby = round(Phase::Lobby { last: None });
        let view = viewing(
            &lobby,
            2,
            &events,
            &names,
            &catalogue,
            crate::events::views::view_of,
        );
        assert!(view.objects.is_empty());
        assert!(matches!(view.marks[..], [MapMark::Line { .. }]));
        let menu = viewing(&lobby, 2, &events, &names, &catalogue, menu).unwrap();
        assert!(menu.row(menus::rows::START).is_none());
        let running = round(Phase::Running {
            start: 0.0,
            play: Play::Infected(Spread {
                infections: vec![infection(2, "Ben", None, 30.0)],
            }),
        });
        let view = viewing(
            &running,
            2,
            &events,
            &names,
            &catalogue,
            crate::events::views::view_of,
        );
        let fence = events[0].area.as_ref().unwrap().fence.len();
        assert_eq!(view.objects.len(), fence);
        assert!((view.objects.iter()).all(|o| matches!(o.kind, ObjectKind::Barrier { .. })));
        assert_eq!(view.marks.len(), 3);
        assert!(view.rules.private);
        assert_eq!(view.rules.held_until, None);
    }
}

#[cfg(test)]
mod gerach {
    use std::collections::HashMap;

    use super::{Settings, Spread};
    use crate::events::EventKind;
    use crate::events::round::{Game, Phase, Play, Round};
    use crate::terrain::Terrain;

    /// The repo's Infected at Gerach: its area resolves (the marker inside, road spots
    /// all over it), its fence stands clear of every house, its boards follow the
    /// ground closely enough, and the view with the fence stays small enough to be sent
    /// whole on each infection.
    #[test]
    fn gerachs_area_is_fenced_clear_of_the_houses() {
        let terrain = Terrain::baked();
        let mut events = crate::events::parse(crate::events::LIST).unwrap();
        crate::events::resolve(&mut events, &terrain).unwrap();
        let (e, event) = (events.iter().enumerate())
            .find(|(_, event)| event.kind == EventKind::Infected)
            .expect("Infected in the list");
        let area = event.area.as_ref().unwrap();
        let length: f32 = (area.edges()).map(|(a, b)| a.distance(b)).sum();
        println!(
            "{}: {} points, {length:.0} m round, {} barriers, {} road spots",
            event.name,
            area.outline.len(),
            area.fence.len(),
            area.spots.len()
        );
        assert!(area.spots.len() >= 50, "{}", area.spots.len());
        // Every house wholly on one side, and this far from the fence at least (m).
        const CLEAR: f32 = 5.0;
        for building in &terrain.buildings {
            let inside = area.contains(building.outline[0]);
            for &p in &building.outline {
                assert_eq!(area.contains(p), inside, "a house across the fence at {p}");
                assert!(area.depth(p).abs() >= CLEAR, "a house by the fence at {p}");
            }
        }
        // How far the boards (straight between their ends' ground) are off the ground
        // between (m): above it, or into it.
        let off = (area.fence.iter())
            .map(|barrier| super::off_ground(barrier, &terrain))
            .fold(0.0, f32::max);
        println!("boards up to {off:.2} m off the ground");
        assert!(off < 0.6, "{off} m");
        // The view of a running round.
        let round = Round {
            event: e as u16,
            players: (1..=8).collect(),
            host: 1,
            game: Game::Infected(Settings::default()),
            phase: Phase::Running {
                start: 0.0,
                play: Play::Infected(Spread::default()),
            },
            best: Vec::new(),
            grid: Vec::new(),
            ai_room: 0,
            preparing: false,
        };
        let names = HashMap::new();
        let catalogue = crate::catalogue::builtin();
        let view = crate::events::views::viewing(
            &round,
            2,
            &events,
            &names,
            &catalogue,
            crate::events::views::view_of,
        );
        let bytes = crate::net::wire::encode(&view).len();
        println!("the view: {bytes} B");
        assert!(view.objects.len() <= crate::events::view::MOST_OBJECTS);
        assert!(bytes < 20_000, "{bytes} B");
    }

    /// Everyone starts on the Laimbachtalhalle's parking lot: enough spots for a big
    /// round, every one inside the lot and the area, apart from the others and clear of
    /// every obstacle with the parked cars in, all facing one way, the first by the marker.
    #[test]
    fn gerachs_infected_starts_on_the_parking_lot() {
        use crate::traffic::parked;
        let mut terrain = Terrain::baked();
        let cars = parked::cars(
            &terrain,
            &parked::spots(&terrain, &terrain.obstacles),
            &crate::catalogue::builtin(),
        );
        let solids = cars.iter().map(|car| car.solid).collect();
        terrain.obstacles = terrain.obstacles.with_parked(solids);
        let mut events = crate::events::parse(crate::events::LIST).unwrap();
        crate::events::resolve(&mut events, &terrain).unwrap();
        let event = (events.iter())
            .find(|event| event.kind == EventKind::Infected)
            .expect("Infected in the list");
        let (area, at) = (event.area.as_ref().unwrap(), event.at);
        let lot = terrain.lot_at(at).expect("the marker on a parking lot");
        let spots = area.lot_spots(&terrain, at);
        println!("{} start spots on the lot", spots.len());
        assert!(spots.len() >= 16, "{}", spots.len());
        assert!(
            spots[0].0.distance(at) < crate::terrain::lots::LOT_ROWS,
            "{:?}",
            spots[0]
        );
        for (i, &(p, yaw)) in spots.iter().enumerate() {
            assert!(
                lot.depth(p) >= crate::terrain::lots::LOT_IN,
                "{p} off the lot"
            );
            assert!(
                area.depth(p) >= crate::terrain::lots::LOT_IN,
                "{p} by the fence"
            );
            assert_eq!(yaw, spots[0].1);
            for b in terrain.obstacles.near(p, 10.0) {
                let local = bevy::math::Vec2::from_angle(-b.angle).rotate(p - b.center);
                let gap = (local.abs() - b.half).max(bevy::math::Vec2::ZERO).length();
                assert!(
                    gap >= crate::terrain::lots::LOT_CLEAR,
                    "{p} {gap} m from an obstacle"
                );
            }
            for &(q, _) in &spots[..i] {
                assert!(
                    p.distance(q) >= crate::terrain::lots::LOT_COLUMNS - 0.01,
                    "{p} by {q}"
                );
            }
        }
    }

    /// Rounds start on a parking lot: a marker on none is refused as the area comes on the map, and
    /// one on a lot without room for a car; there's room for a full round on Gerach's.
    #[test]
    fn a_marker_has_to_be_on_a_parking_lot_with_room() {
        use crate::physics::collision::{Obstacles, Upright};
        use bevy::prelude::*;
        let mut terrain = crate::terrain::Terrain::baked();
        let mut events = crate::events::parse(crate::events::LIST).unwrap();
        events.retain(|event| event.kind == EventKind::Infected);
        let mut area = events[0].area.clone().unwrap();
        let at = events[0].at;
        area.resolve(&terrain, at).unwrap();
        // (Players and as many AI cars as there can be, each as far from the others as a car
        // needs to get out.)
        assert_eq!(area.ai_places(8), super::MOST_AI);
        for (i, (p, _)) in area.starts[..1 + super::MOST_AI].iter().enumerate() {
            for (q, _) in &area.starts[..i] {
                assert!(p.distance(*q) >= super::APART, "{p} by {q}");
            }
        }
        let street = (area.spots.iter())
            .find(|(p, _)| terrain.lot_at(*p).is_none() && area.depth(*p) > 30.0)
            .unwrap();
        let refused = area.resolve(&terrain, street.0).unwrap_err();
        assert!(refused.contains("on a parking lot"), "{refused}");
        // Something standing all over the lot.
        terrain.obstacles = Obstacles::new(
            vec![Upright {
                center: at,
                half: Vec2::splat(200.0),
                bottom: -1000.0,
                top: 1000.0,
                angle: 0.0,
            }],
            64.0,
        );
        let refused = area.resolve(&terrain, at).unwrap_err();
        assert!(refused.contains("no room"), "{refused}");
    }
}
