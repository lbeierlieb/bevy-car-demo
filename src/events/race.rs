//! Races and time trials: an event's routes, the course a round drives (a route so many
//! laps), its gates and starting grid, the host's settings, how a race stands and how it
//! ended.
//!
//! A route is made in the race editor (`cargo run --bin races`): its grid spots, placed
//! and turned by hand, and its checkpoints, each a gate. Stopping on a race's marker asks
//! whether to drive a time trial (alone, in a round of one, in a realm of one) or race
//! (into the lobby there: the first one in opens it and sets things). Running, everyone
//! is put on the route's grid (pole is the spot nearest its first checkpoint) and held
//! for the countdown; the clock runs from the green light. The server judges who passed
//! which gate from the cars' states, in order (a gate missed has to be gone back for). A
//! sprint's gates are its checkpoints, the last the finish; a loop's lap is its
//! checkpoints from the second on and the first again (passing the first from the grid
//! is the start, not a gate). Once the first racer is through, the others have
//! `FINISH_GRACE` to finish. A time trial's times go on the server's list of best times
//! (for the session), per route and traffic, each with the car it was driven in.

use crate::maths;
use std::cmp::Ordering;

use bevy::prelude::*;

use crate::net::protocol::PlayerId;
use crate::weather::Source;

/// The most racers in a round (and grid spots on a route).
pub const MAX_RACERS: usize = 16;
/// The countdown before the green light (s).
pub const COUNTDOWN: f64 = 5.0;
/// Once the first racer is through, the others have this long (s).
pub const FINISH_GRACE: f64 = 60.0;
/// Going against the course faster than this (m/s), for this long (s), is the wrong way;
/// only this near the line (m: not on the way from the grid to a loop's first gate).
const WRONG_SPEED: f32 = 3.0;
pub const WRONG_TIME: f64 = 1.5;
const WRONG_NEAR: f32 = 30.0;
/// What the laps can be set to.
pub const LAPS: (u8, u8) = (1, 20);
/// A gate reaches this far past the road's edge on either side (m): running wide counts.
const GATE_REACH: f32 = 6.0;
/// A route's lap (a sprint's whole way) must be this long at least (m).
pub const SHORTEST: f32 = 500.0;
/// A car moving further than this between two of its states didn't drive through a gate
/// (it was put somewhere: m).
const JUMP: f32 = 60.0;
/// Best times kept per route and traffic.
pub const BEST_KEPT: usize = 10;

/// A place on a route's grid: where a car's middle stands, and the way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSpot {
    pub at: Vec2,
    /// Compass degrees (0 north, 90 east), as the server's spawn.
    pub heading: f32,
}

impl GridSpot {
    /// The way it faces in the map frame (x east, z south).
    pub fn forward(&self) -> Vec2 {
        let h = self.heading.to_radians();
        Vec2::new(maths::sin(h), -maths::cos(h))
    }

    /// The yaw a car standing on it has.
    pub fn yaw(&self) -> f32 {
        yaw(self.forward())
    }

    /// The heading (compass degrees, 0..360) of a direction in the map frame.
    pub fn heading_of(forward: Vec2) -> f32 {
        maths::atan2(forward.x, -forward.y)
            .to_degrees()
            .rem_euclid(360.0)
    }
}

/// Puts `grid` in order, pole first: by distance to `first`, the route's first
/// checkpoint.
pub fn order_grid(grid: &mut [GridSpot], first: Vec2) {
    grid.sort_by(|a, b| a.at.distance(first).total_cmp(&b.at.distance(first)));
}

/// A route of a race event: as the server's list has it (`grid`, `checkpoints`) and along
/// the roads (`line`, with the road's width at each point; a loop's last point is its
/// first; `marks`, each checkpoint's place in the line).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub name: String,
    /// Round and round (laps), or from one end to the other.
    pub looped: bool,
    /// Pole first.
    pub grid: Vec<GridSpot>,
    pub checkpoints: Vec<Vec2>,
    pub line: Vec<Vec2>,
    pub widths: Vec<f32>,
    /// Each checkpoint's index in `line` (a loop's has its first again at the end).
    pub marks: Vec<u16>,
    /// Across the roads it doesn't take at the junctions it passes (`routes::Roads`), but
    /// within `OPEN_REACH` of one of `open`, and the ones `placed` by hand.
    pub barriers: Vec<Barrier>,
    /// Barriers placed by hand (shortcuts across car parks and fields), and where the
    /// race editor took away found ones (as the server's list has them).
    pub placed: Vec<Barrier>,
    pub open: Vec<Vec2>,
}

/// A found barrier this near one of a route's `open` points isn't put (m).
pub const OPEN_REACH: f32 = 8.0;

pub use super::barriers::{BARRIER_DEPTH, BARRIER_HEIGHT, Barrier, barrier_obstacles};

impl Route {
    /// Its length along the roads (one lap; m).
    pub fn length(&self) -> f32 {
        self.line.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    /// "Loop" or "Sprint", for people.
    pub fn kind(&self) -> &'static str {
        if self.looped { "Loop" } else { "Sprint" }
    }

    /// How many can race on it.
    pub fn spots(&self) -> usize {
        self.grid.len().min(MAX_RACERS)
    }

    /// The route as lines of an events file (under a `race` line).
    pub fn text(&self) -> String {
        let kind = if self.looped { "loop" } else { "sprint" };
        let mut text = format!("route {kind} {}\n", self.name);
        for spot in &self.grid {
            text += &format!(
                "  grid {:.1} {:.1} {:.0}\n",
                spot.at.x, spot.at.y, spot.heading
            );
        }
        for p in &self.checkpoints {
            text += &format!("  {:.1} {:.1}\n", p.x, p.y);
        }
        for b in &self.placed {
            text += &format!(
                "  barrier {:.1} {:.1} {:.0} {:.1}\n",
                b.at.x,
                b.at.y,
                GridSpot::heading_of(b.out),
                b.width
            );
        }
        for p in &self.open {
            text += &format!("  open {:.1} {:.1}\n", p.x, p.y);
        }
        text
    }
}

/// A checkpoint: a line across the course at `s` metres along it, `half` either side of
/// `point`, crossed forwards (along `forward`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gate {
    pub s: f32,
    pub point: Vec2,
    pub forward: Vec2,
    /// The road's width there (m).
    pub width: f32,
    pub half: f32,
}

impl Gate {
    /// Whether a car going from `from` to `to` passed through it forwards.
    pub fn crossed(&self, from: Vec2, to: Vec2) -> bool {
        let (a, b) = (
            (from - self.point).dot(self.forward),
            (to - self.point).dot(self.forward),
        );
        if !(a < 0.0 && b >= 0.0) || from.distance(to) > JUMP {
            return false;
        }
        let at = from.lerp(to, a / (a - b));
        let side = Vec2::new(-self.forward.y, self.forward.x);
        (at - self.point).dot(side).abs() <= self.half
    }

    /// The yaw a car facing through it has.
    pub fn yaw(&self) -> f32 {
        yaw(self.forward)
    }
}

fn yaw(forward: Vec2) -> f32 {
    maths::atan2(-forward.x, -forward.y)
}

/// A gate faces the way the line goes over this far before and after it (m).
const GATE_LOOK: f32 = 10.0;

/// The gates of a route's checkpoints (all of them, in order: a loop's first at both
/// ends of its line), each across the line at its mark, facing the way the line goes
/// there (the way in and out over `GATE_LOOK` averaged).
pub fn checkpoint_gates(route: &Route) -> Vec<Gate> {
    let line = &route.line;
    let n = line.len();
    if n < 2 {
        return Vec::new();
    }
    let mut at = vec![0.0];
    for pair in line.windows(2) {
        at.push(at.last().unwrap() + pair[0].distance(pair[1]));
    }
    let closed = route.looped && line.first() == line.last();
    // From point `i`, the way to the first point `GATE_LOOK` away going `step` (round a
    // closed loop), or to the last there is.
    let look = |i: usize, step: isize| {
        let from = line[i];
        let mut j = i as isize;
        let mut to = from;
        for _ in 0..n {
            j += step;
            if j < 0 || j >= n as isize {
                if !closed {
                    break;
                }
                // Past the end of a loop's line is past its start (the same point).
                j = if j < 0 { n as isize - 2 } else { 1 };
            }
            to = line[j as usize];
            if to.distance(from) >= GATE_LOOK {
                break;
            }
        }
        (to - from).normalize_or_zero()
    };
    (route.marks.iter())
        .map(|&mark| {
            let i = usize::from(mark).min(n - 1);
            let (into, out) = (-look(i, -1), look(i, 1));
            let along = if out == Vec2::ZERO { into } else { out };
            let forward = (into + out).normalize_or(along.normalize_or(Vec2::NEG_Y));
            let width = route.widths[i];
            Gate {
                s: at[i],
                point: line[i],
                forward,
                width,
                half: width / 2.0 + GATE_REACH,
            }
        })
        .collect()
}

/// A route driven so many laps: its line from its first checkpoint, its gates and grid.
#[derive(Clone, Debug)]
pub struct Course {
    pub looped: bool,
    pub laps: u16,
    pub line: Vec<Vec2>,
    pub widths: Vec<f32>,
    /// Distance along the line to each point (m).
    pub at: Vec<f32>,
    /// One lap's gates, in order; the last is the finish (a loop's: its first
    /// checkpoint's).
    pub gates: Vec<Gate>,
    /// Pole first.
    pub grid: Vec<GridSpot>,
    pub barriers: Vec<Barrier>,
}

impl Course {
    /// `route`, `laps` times round if it's a loop.
    pub fn new(route: &Route, laps: u8) -> Self {
        let mut at = vec![0.0];
        for pair in route.line.windows(2) {
            at.push(at.last().unwrap() + pair[0].distance(pair[1]));
        }
        let mut gates = checkpoint_gates(route);
        if route.looped && !gates.is_empty() {
            // The first checkpoint ends each lap (its gate at the line's end).
            gates.remove(0);
        }
        Self {
            looped: route.looped,
            laps: if route.looped {
                u16::from(laps.max(1))
            } else {
                1
            },
            line: route.line.clone(),
            widths: route.widths.clone(),
            at,
            gates,
            grid: route.grid.clone(),
            barriers: route.barriers.clone(),
        }
    }

    /// One lap's length (m).
    pub fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The gates to pass, all laps.
    pub fn total(&self) -> usize {
        self.gates.len() * usize::from(self.laps)
    }

    /// The gate after `passed` of them.
    pub fn next(&self, passed: usize) -> &Gate {
        &self.gates[passed % self.gates.len()]
    }

    /// Whether passing gate number `passed` (counting from 1) ends a lap.
    pub fn ends_lap(&self, passed: usize) -> bool {
        passed > 0 && passed.is_multiple_of(self.gates.len())
    }

    /// The point `s` along the line (clamped to it), the line's direction there and the
    /// road's width.
    pub fn point(&self, s: f32) -> (Vec2, Vec2, f32) {
        let n = self.line.len();
        let i = self.at.partition_point(|&a| a <= s).clamp(1, n - 1) - 1;
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((s - self.at[i]) / span).clamp(0.0, 1.0);
        let forward = (self.line[i + 1] - self.line[i]).normalize_or(Vec2::NEG_Y);
        let width = self.widths[i] + (self.widths[i + 1] - self.widths[i]) * t;
        (self.line[i].lerp(self.line[i + 1], t), forward, width)
    }

    /// How many grid spots it has.
    #[cfg(test)]
    pub fn spots(&self) -> usize {
        self.grid.len()
    }

    /// Where the racer in `slot` (0: pole) starts, and the yaw they face.
    pub fn grid(&self, slot: usize) -> (Vec2, f32) {
        match self.grid.get(slot).or(self.grid.last()) {
            Some(spot) => (spot.at, spot.yaw()),
            None => {
                let (point, forward, _) = self.point(0.0);
                (point, yaw(forward))
            }
        }
    }

    /// Where a racer who passed `passed` gates is put back (R): at the last gate they
    /// passed, in the right-hand half of the road, or on their grid spot if none.
    pub fn reset_spot(&self, passed: usize, slot: usize) -> (Vec2, f32) {
        if passed == 0 {
            return self.grid(slot);
        }
        let gate = self.next(passed - 1);
        let right = Vec2::new(-gate.forward.y, gate.forward.x);
        let lane = (gate.width / 4.0).min(2.0);
        (gate.point + right * lane, gate.yaw())
    }

    /// How far along one lap the point of the line nearest to `p` is, looking only within
    /// `from..to` metres along (m), the line's direction there, and how far `p` is from
    /// it (m).
    pub fn nearest(&self, p: Vec2, from: f32, to: f32) -> Option<(f32, Vec2, f32)> {
        (self.line.windows(2).zip(self.at.windows(2)))
            .filter(|(_, at)| at[1] >= from && at[0] <= to)
            .map(|(pair, at)| {
                let (a, b) = (pair[0], pair[1]);
                let t = crate::road_graph::along_segment(p, a, b);
                let distance = a.lerp(b, t).distance(p);
                (
                    at[0] + t * (at[1] - at[0]),
                    (b - a).normalize_or(Vec2::NEG_Y),
                    distance,
                )
            })
            .min_by(|x, y| x.2.total_cmp(&y.2))
    }
}

/// Whether a car at `p` going `velocity` (x, z) goes the wrong way round `course`, having
/// passed `passed` gates: against the line near where it should be (between the gate last
/// passed and the next).
pub fn wrong_way(course: &Course, passed: usize, p: Vec2, velocity: Vec2) -> bool {
    if passed >= course.total() {
        return false;
    }
    let next = course.next(passed).s;
    let last = if passed.is_multiple_of(course.gates.len()) {
        0.0
    } else {
        course.next(passed - 1).s
    };
    let Some((_, forward, off)) = course.nearest(p, last - 50.0, next + 50.0) else {
        return false;
    };
    off <= WRONG_NEAR && velocity.length() > WRONG_SPEED && velocity.normalize().dot(forward) < -0.3
}

/// An AI driver in a race's lobby: the car it drives, stock (its trim, by its place in
/// the server's catalogue). Its name and its share of the difficulty's spread come from
/// its place in the list (`ai::name`, `ai::skill`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AiDriver {
    pub trim: u16,
}

/// Which cars the players race in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cars {
    /// Everyone their own (as they are).
    #[default]
    Own,
    /// Everyone lent a stock car of this trim (its place in the server's catalogue), full
    /// and on fresh tires, for the race; their own back afterwards as it was.
    Trim(u16),
}

impl Cars {
    /// The trim a new AI driver drives: the players' if they're lent one, else `start`
    /// (the start car's).
    pub fn new_ai_trim(self, start: u16) -> u16 {
        match self {
            Self::Trim(trim) => trim,
            Self::Own => start,
        }
    }
}

/// At most `most` AI drivers in a lobby's list, and no traffic with any: they're either-or.
pub fn clamp_ai(ai: &mut Vec<AiDriver>, traffic: &mut bool, most: usize) {
    ai.truncate(most);
    if !ai.is_empty() {
        *traffic = false;
    }
}

/// Puts `start` (the start car's trim) for any of the AI `drivers`' trims and the players'
/// lent one (`cars`) that isn't among the catalogue's `trims`.
pub fn known_trims<'a>(
    drivers: impl IntoIterator<Item = &'a mut AiDriver>,
    cars: &mut Cars,
    trims: usize,
    start: u16,
) {
    let known = |trim: &mut u16| {
        if usize::from(*trim) >= trims {
            *trim = start;
        }
    };
    for driver in drivers {
        known(&mut driver.trim);
    }
    if let Cars::Trim(trim) = cars {
        known(trim);
    }
}

/// The difficulties AI drivers can be set to, for people.
pub const DIFFICULTIES: [&str; 3] = ["Easy", "Medium", "Hard"];

/// What the host sets (and a time trial's driver).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Which of the event's routes.
    pub route: u8,
    /// How many laps, on a loop.
    pub laps: u8,
    /// Whether there's traffic (the round's own). Not in a race with AI drivers.
    pub traffic: bool,
    /// Whether the racers' cars run into each other (else they're ghosts to each other,
    /// though not to traffic). Races only.
    pub collisions: bool,
    /// Whether R calls the rescue helicopter, which puts the car back at the last gate it
    /// passed (its flight is the penalty). Races only: a time trial is restarted instead.
    pub resets: bool,
    /// The players' cars (a time trial's driver's: their own or a lent trim).
    pub cars: Cars,
    /// The round's weather: the world's as it comes, or a state held all through.
    pub weather: Source,
    /// The AI drivers (races only), and how good they are (an index into
    /// `DIFFICULTIES`).
    pub ai: Vec<AiDriver>,
    pub ai_skill: u8,
    /// The host's grid order, P1 first, once they changed it (`grid_order` says who
    /// stands where).
    pub grid: Option<Vec<Entrant>>,
}

/// Who stands on a race's grid: a player, or an AI driver (its place in `Settings::ai`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entrant {
    Player(PlayerId),
    Ai(u8),
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            route: 0,
            laps: 3,
            traffic: false,
            collisions: true,
            resets: true,
            cars: Cars::Own,
            weather: Source::World,
            ai: Vec::new(),
            ai_skill: 1,
            grid: None,
        }
    }
}

impl Settings {
    /// Within what can be set, for an event with `routes` routes.
    pub fn clamped(self, routes: usize) -> Self {
        Self {
            route: self.route.min(routes.saturating_sub(1).min(255) as u8),
            laps: self.laps.clamp(LAPS.0, LAPS.1),
            ai_skill: self.ai_skill.min(DIFFICULTIES.len() as u8 - 1),
            ..self
        }
    }

    /// At most `most` AI drivers, each in one of the catalogue's `trims`, and the
    /// players' cars one of them too (`start` instead of one that isn't). AI drivers and
    /// traffic are either-or: with AI drivers, no traffic.
    pub fn clamp_ai(&mut self, most: usize, trims: usize, start: u16) {
        clamp_ai(&mut self.ai, &mut self.traffic, most);
        known_trims(&mut self.ai, &mut self.cars, trims, start);
    }

    /// The trim a new AI driver drives: the players' if they're lent one, else `start`
    /// (the start car's).
    pub fn new_ai_trim(&self, start: u16) -> u16 {
        self.cars.new_ai_trim(start)
    }

    /// The grid's order, P1 first, of the lobby's `players` (in the order they came) and
    /// the AI drivers: the host's (`grid`) as far as they're still in, then the others
    /// (players who came since, AI drivers added since); before the host changed it, the
    /// players in the order they came, then the AI drivers.
    pub fn grid_order(&self, players: &[PlayerId]) -> Vec<Entrant> {
        let ai = (0..self.ai.len().min(usize::from(u8::MAX) + 1)).map(|i| Entrant::Ai(i as u8));
        let all: Vec<Entrant> = (players.iter().map(|&p| Entrant::Player(p)))
            .chain(ai)
            .collect();
        let mut order: Vec<Entrant> = Vec::with_capacity(all.len());
        for &entrant in self.grid.iter().flatten().chain(&all) {
            if all.contains(&entrant) && !order.contains(&entrant) {
                order.push(entrant);
            }
        }
        order
    }

    /// `entrant` moved a place up the grid (`up`, towards pole) or down, if it can go
    /// there: whether it moved.
    pub fn move_entrant(&mut self, players: &[PlayerId], entrant: Entrant, up: bool) -> bool {
        let mut order = self.grid_order(players);
        let Some(at) = order.iter().position(|&e| e == entrant) else {
            return false;
        };
        let to = if up { at.checked_sub(1) } else { Some(at + 1) };
        let Some(to) = to.filter(|&to| to < order.len()) else {
            return false;
        };
        order.swap(at, to);
        self.grid = Some(order);
        true
    }

    /// The grid in a random order, by `seed` (the server's clock).
    pub fn shuffle(&mut self, players: &[PlayerId], seed: u64) {
        let mut order = self.grid_order(players);
        // Fisher-Yates on splitmix64.
        let mut state = seed;
        let mut next = || {
            state = state.wrapping_add(maths::SPLITMIX);
            maths::scramble(state)
        };
        for i in (1..order.len()).rev() {
            let j = (next() % (i as u64 + 1)) as usize;
            order.swap(i, j);
        }
        self.grid = Some(order);
    }

    /// The AI driver at `slot` removed: off the host's grid too, the ones after it a
    /// place on in `ai` (so each keeps its place on the grid).
    pub fn remove_ai(&mut self, slot: usize) {
        if slot >= self.ai.len() {
            return;
        }
        self.ai.remove(slot);
        if let Some(grid) = &mut self.grid {
            grid.retain(|&e| e != Entrant::Ai(slot as u8));
            for entrant in grid {
                if let Entrant::Ai(i) = entrant
                    && usize::from(*i) > slot
                {
                    *i -= 1;
                }
            }
        }
    }
}

/// A racer's way through a round under way.
#[derive(Clone, Debug, PartialEq)]
pub struct Racer {
    pub player: PlayerId,
    /// As they were called.
    pub name: String,
    /// The gates passed, all laps.
    pub gates: u16,
    /// When they passed the last of them (s, the server's clock; the green light's time
    /// before the first).
    pub at: f64,
    /// Their laps' times, those done (a sprint's one is the whole way; s).
    pub laps: Vec<f32>,
    /// Their time from the green light to the finish, once through (s).
    pub finished: Option<f32>,
    /// They left the round.
    pub left: bool,
    /// An AI driver.
    pub ai: bool,
}

impl Racer {
    pub fn best_lap(&self) -> Option<f32> {
        self.laps.iter().copied().min_by(f32::total_cmp)
    }
}

/// How a race (or time trial) under way stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    /// In the order they came into the round.
    pub racers: Vec<Racer>,
    /// When the round ends, once the first racer is through (s, the server's clock).
    pub closes: Option<f64>,
}

impl Standing {
    /// The racers in the order they're placed: those through by their time, then by the
    /// gates passed and who passed the last one first; those who left last.
    pub fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.racers.len()).collect();
        order.sort_by(|&a, &b| {
            let (a, b) = (&self.racers[a], &self.racers[b]);
            (a.left.cmp(&b.left)).then_with(|| match (a.finished, b.finished) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => (b.gates.cmp(&a.gates)).then(a.at.total_cmp(&b.at)),
            })
        });
        order
    }
}

/// A racer's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Their time, if they finished (s).
    pub time: Option<f32>,
    pub best_lap: Option<f32>,
    pub left: bool,
    /// An AI driver.
    pub ai: bool,
}

/// How a race or time trial ended: everyone in the order they placed.
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    /// The route, as it was called.
    pub route: String,
    pub entries: Vec<Entry>,
}

impl Results {
    pub fn of(standing: &Standing, route: String) -> Self {
        let entries = (standing.order().into_iter())
            .map(|i| {
                let racer = &standing.racers[i];
                Entry {
                    name: racer.name.clone(),
                    time: racer.finished,
                    best_lap: racer.best_lap(),
                    left: racer.left,
                    ai: racer.ai,
                }
            })
            .collect();
        Self { route, entries }
    }

    /// For people, in a line.
    pub fn text(&self) -> String {
        match self.entries.first() {
            Some(Entry {
                name,
                time: Some(time),
                ..
            }) => format!("{name} won in {}", clock(*time)),
            _ => "Nobody finished".into(),
        }
    }
}

/// What a best time driven in one's own car says it was driven in.
pub const OWN_CAR: &str = "own car";

/// A time as minutes, seconds and tenths.
pub fn clock(seconds: f32) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u32;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// A best time on the server's list: each driver's best in each car.
#[derive(Clone, Debug, PartialEq)]
pub struct Best {
    pub name: String,
    /// The car it was driven in, for people: the lent trim's name, or `OWN_CAR`.
    pub car: String,
    /// A loop's lap, a sprint's whole way (s).
    pub time: f32,
}

/// What a player in a race or time trial is shown (the server's: see `views`), a part
/// each; each builder's own helpers go beside it, its imports inside it.
pub mod shown {
    use crate::events::round::{Action, Round};
    use crate::events::view::*;
    use crate::events::views::Viewer;
    use crate::net::protocol::PlayerId;

    // The menus: the window, the central menu's rows, and acts on them.

    /// The menus' ids, rows and helpers (a drag race's lobby shares some).
    pub mod menus {
        use crate::events::race::{AiDriver, Cars, DIFFICULTIES, Settings};
        use crate::events::round::Round;
        use crate::events::view::{Act, Row};
        use crate::net::protocol::PlayerId;
        use crate::weather::{Kind, Source};

        /// The menus' ids and widths.
        pub const LOBBY: u16 = 1;
        pub const QUESTION: u16 = 2;
        pub const WIDTH: f32 = 460.0;
        pub const QUESTION_WIDTH: f32 = 440.0;

        /// The rows' ids: each player's row `PLAYER_ROWS` on; each AI driver's car and
        /// remove rows `AI_ROWS` on, two per driver; the last results' (and the
        /// question's routes) `RESULT_ROWS` on, the best times' `BEST_ROWS` on.
        pub mod rows {
            pub const WAITING: u16 = 2;
            pub const START: u16 = 3;
            pub const RESULTS: u16 = 20;
            pub const RACERS: u16 = 30;
            pub const SHUFFLE: u16 = 31;
            pub const CARS: u16 = 40;
            pub const PLAYERS_DRIVE: u16 = 41;
            pub const LENT: u16 = 42;
            pub const AI: u16 = 43;
            pub const ADD_AI: u16 = 44;
            pub const NO_AI: u16 = 45;
            pub const DIFFICULTY: u16 = 46;
            pub const WEATHER: u16 = 47;
            pub const RACE: u16 = 50;
            pub const ROUTE: u16 = 51;
            pub const LAPS: u16 = 52;
            pub const TRAFFIC: u16 = 53;
            pub const NO_TRAFFIC: u16 = 54;
            pub const COLLIDE: u16 = 55;
            pub const COLLIDE_NOTE: u16 = 56;
            pub const RESETS: u16 = 57;
            pub const RESETS_NOTE: u16 = 58;
            pub const WHO_SETS: u16 = 59;
            pub const BEST: u16 = 60;
            pub const TRIAL: u16 = 70;
            pub const LOBBY: u16 = 71;
            pub const ABOUT: u16 = 72;
            pub const ROUTES: u16 = 73;
            pub const AI_ROWS: u16 = 0x1000;
            pub const RESULT_ROWS: u16 = 0x2000;
            pub const BEST_ROWS: u16 = 0x3000;
            pub const PLAYER_ROWS: u16 = 0x4000;
        }

        /// The row of `player` among the racers (or a hunt's or drag race's players).
        pub fn player_row(player: PlayerId) -> u16 {
            rows::PLAYER_ROWS + (player % 0x3fff) as u16
        }

        /// The name of the catalogue's trim `trim` (by its place), for people.
        pub fn trim_name(catalogue: &crate::catalogue::Catalogue, trim: u16) -> String {
            (catalogue.trims.get(usize::from(trim))).map_or_else(String::new, |t| t.name.clone())
        }

        /// Which cars a lobby's players race in (a drag race's too): "Players drive" their
        /// own or one of the catalogue's trims, and what that means; `ids` the choice's and
        /// the note's rows. `alone`: a time trial's driver ("You drive").
        pub fn players_cars(
            cars: Cars,
            catalogue: &crate::catalogue::Catalogue,
            ids: (u16, u16),
            alone: bool,
            list: &mut Vec<Row>,
        ) {
            let (label, own, note) = if alone {
                (
                    "You drive",
                    "Your own car",
                    "You're lent this car for the time trial: stock, full and on fresh tires. \
                     Your own comes back afterwards as it was.",
                )
            } else {
                (
                    "Players drive",
                    "Their own cars",
                    "Everyone is lent this car for the race: stock, full and on fresh tires. \
                     Your own comes back afterwards as it was.",
                )
            };
            list.push(cars_row(ids.0, label, own, cars, catalogue));
            if cars != Cars::Own {
                list.push(Row::note(ids.1, note));
            }
        }

        /// The choice of the players' cars (a race's, drag race's or hunt's), `own` their
        /// own and then the catalogue's trims; `cars_chosen` reads it back.
        pub fn cars_row(
            id: u16,
            label: &str,
            own: &str,
            cars: Cars,
            catalogue: &crate::catalogue::Catalogue,
        ) -> Row {
            let options = std::iter::once(own.to_string())
                .chain((0..catalogue.trims.len() as u16).map(|trim| trim_name(catalogue, trim)))
                .collect();
            let index = match cars {
                Cars::Own => 0,
                Cars::Trim(trim) => usize::from(trim) + 1,
            };
            Row::choice(id, label, options, index)
        }

        /// The players' cars chosen in the row `cars_row` made (its option `index`).
        pub fn cars_chosen(index: u16) -> Cars {
            match index {
                0 => Cars::Own,
                i => Cars::Trim(i - 1),
            }
        }

        /// The choice of a round's weather: the world's as it comes ("Current weather"),
        /// or one of the states held all through; `weather_chosen` reads it back.
        pub fn weather_row(id: u16, weather: Source) -> Row {
            let options = std::iter::once("Current weather".to_string())
                .chain(Kind::ALL.iter().map(|kind| kind.name().to_string()))
                .collect();
            let index = match weather {
                Source::World => 0,
                Source::Fixed(kind) => 1 + Kind::ALL.iter().position(|&k| k == kind).unwrap_or(0),
            };
            Row::choice(id, "Weather", options, index)
        }

        /// The weather chosen in the row `weather_row` made (its option `index`).
        pub fn weather_chosen(index: u16) -> Option<Source> {
            match index {
                0 => Some(Source::World),
                i => Kind::ALL
                    .get(usize::from(i) - 1)
                    .map(|&kind| Source::Fixed(kind)),
            }
        }

        /// The difficulties' names, for a choice.
        pub fn difficulties() -> Vec<String> {
            DIFFICULTIES.iter().map(|d| d.to_string()).collect()
        }

        /// The catalogue's trims' names, for a choice (by their places).
        pub fn trims(catalogue: &crate::catalogue::Catalogue) -> Vec<String> {
            (catalogue.trims.iter()).map(|t| t.name.clone()).collect()
        }

        pub use crate::events::racing::marked;

        /// What `player` is called in a lobby `viewer` sees: "(you)" for themselves.
        pub fn called(viewer: &crate::events::views::Viewer, player: PlayerId) -> String {
            match viewer.name(player) {
                name if player == viewer.player => format!("{name} (you)"),
                name => name.to_string(),
            }
        }

        /// Why "Add AI driver" is greyed out in a race's lobby, if it is: the grid's `spots`
        /// taken, or as `why_no_more` says.
        pub fn why_no_ai(settings: &Settings, round: &Round, spots: usize) -> Option<String> {
            let racers = round.players.len() + settings.ai.len();
            (racers >= spots)
                .then(|| format!("The grid is full ({spots} spots)."))
                .or_else(|| why_no_more(&settings.ai, settings.traffic, round))
        }

        /// Why there's no adding to a lobby's `ai` drivers, if so: the server taking no more,
        /// or traffic on (AI drivers and traffic are either-or).
        pub fn why_no_more(ai: &[AiDriver], traffic: bool, round: &Round) -> Option<String> {
            if ai.len() >= usize::from(round.ai_room) {
                Some("The server takes no more AI drivers now.".to_string())
            } else if traffic {
                Some("Not with traffic.".to_string())
            } else {
                None
            }
        }

        /// The AI driver in `slot` of a lobby's list, called `label` there: its car, to choose,
        /// and its removal.
        pub fn ai_rows(
            slot: usize,
            driver: AiDriver,
            label: String,
            catalogue: &crate::catalogue::Catalogue,
        ) -> [Row; 2] {
            let id = rows::AI_ROWS + 2 * slot as u16;
            let name = crate::events::ai::name(slot);
            [
                Row::choice(id, label, trims(catalogue), usize::from(driver.trim)),
                Row::button_with(id + 1, "    Remove", name),
            ]
        }

        /// Why a lobby with these `ai` drivers can't start, if other rounds have too many of the
        /// server's.
        pub fn too_many(ai: &[AiDriver], round: &Round) -> Option<String> {
            (ai.len() > usize::from(round.ai_room)).then(|| {
                format!(
                    "Other rounds have the server's AI drivers: it takes {} now. Remove some, or \
                     wait for a round to end.",
                    round.ai_room
                )
            })
        }

        /// The AI cars of a lobby of the hunt or Infected (players of the round like the others,
        /// started where they leave spots, no difficulty): each one's rows, and the one that adds
        /// one (`add`: its id and its note's), not while there's `traffic`. `part`: a row more for the
        /// one in a slot, under its car.
        pub fn ai_cars(
            viewer: &crate::events::views::Viewer,
            ai: &[AiDriver],
            traffic: bool,
            add: (u16, u16),
            part: impl Fn(usize) -> Option<Row>,
        ) -> Vec<Row> {
            let (round, hosting) = (viewer.round, viewer.hosting());
            let starts = viewer.event().map_or(&[][..], |event| event.starts());
            let most = crate::events::list::ai_places(starts, round.players.len());
            let why_not = (ai.len() >= most)
                .then(|| format!("{most} AI drivers at most."))
                .or_else(|| why_no_more(ai, traffic, round));
            let theirs = ai.iter().enumerate().flat_map(|(slot, &driver)| {
                let label = marked(&crate::events::ai::name(slot), true);
                let [car, removal] = ai_rows(slot, driver, label, viewer.catalogue);
                [Some(car), part(slot), Some(removal)].into_iter().flatten()
            });
            (theirs.chain(add_ai_rows(add, why_not)))
                .map(|row| {
                    let enabled = row.enabled && hosting;
                    row.enabled(enabled)
                })
                .collect()
        }

        /// The act on one of the rows of `ai_cars` done to the lobby's `ai` drivers, if it's one.
        pub fn ai_cars_act(
            (row, act): (u16, Act),
            add: u16,
            ai: &mut Vec<AiDriver>,
            cars: Cars,
            catalogue: &crate::catalogue::Catalogue,
        ) -> Option<()> {
            if (row, act) == (add, Act::Press) {
                let start = crate::events::ai::start_trim(catalogue);
                ai.push(AiDriver {
                    trim: cars.new_ai_trim(start),
                });
                return Some(());
            }
            match ai_act(row, act, ai.len())? {
                AiAct::Drives(slot, trim) => ai[slot].trim = trim,
                AiAct::Remove(slot) => {
                    ai.remove(slot);
                }
            }
            Some(())
        }

        /// The row that adds an AI driver, greyed out with the reason `why_not` under it.
        pub fn add_ai_rows((add, note): (u16, u16), why_not: Option<String>) -> Vec<Row> {
            let row = Row::button(add, "Add AI driver").enabled(why_not.is_none());
            let why = why_not.map(|why| Row::note(note, why));
            std::iter::once(row).chain(why).collect()
        }

        /// What an act on one of `ai_rows` asks of the lobby's AI drivers.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum AiAct {
            /// The driver in this slot drives this trim.
            Drives(usize, u16),
            Remove(usize),
        }

        /// The act on one of `ai_rows`, if it's one, with `count` drivers in the lobby.
        pub fn ai_act(row: u16, act: Act, count: usize) -> Option<AiAct> {
            if !(rows::AI_ROWS..rows::RESULT_ROWS).contains(&row) {
                return None;
            }
            let slot = usize::from((row - rows::AI_ROWS) / 2);
            match (row % 2, act) {
                _ if slot >= count => None,
                (0, Act::Choose(trim)) => Some(AiAct::Drives(slot, trim)),
                (1, Act::Press) => Some(AiAct::Remove(slot)),
                _ => None,
            }
        }

        #[cfg(test)]
        mod tests {
            use std::collections::HashMap;

            use bevy_egui::egui::{self, Key};

            use super::{player_row, rows};
            use crate::events::menus::{Opened, show};
            use crate::events::race::shown::{act, menu, question};
            use crate::events::race::{AiDriver, Settings};
            use crate::events::round::{Action, Game, Phase, Round};
            use crate::events::view::{Act, Menu, MenuAct, RowKind};
            use crate::events::views::{Asker, viewing};

            fn lobby(players: Vec<u32>) -> Round {
                Round {
                    event: 0,
                    host: players[0],
                    players,
                    game: Game::Race(Settings::default()),
                    phase: Phase::Lobby { last: None },
                    best: Vec::new(),
                    grid: Vec::new(),
                    ai_room: 3,
                    preparing: false,
                }
            }

            fn names() -> HashMap<u32, String> {
                HashMap::from([(1, "Anna".to_string()), (2, "Ben".to_string())])
            }

            fn act_on(menu: &Menu, row: u16, act: Act) -> MenuAct {
                MenuAct {
                    menu: menu.id,
                    rev: 0,
                    seq: 1,
                    row,
                    act,
                }
            }

            /// The lobby with the arrows, as the game shows it: on "Traffic", right turns
            /// it on (greying out "Add AI driver", with its reason above) and the focus
            /// stays there, so left turns it off again; with an AI driver, "Traffic" is
            /// greyed out with its reason.
            #[test]
            fn traffic_and_ai_drivers_grey_each_other_out() {
                let events = crate::events::parse(crate::events::tests::RING).unwrap();
                let catalogue = crate::catalogue::builtin();
                let names = names();
                let mut round = lobby(vec![1]);
                let ctx = egui::Context::default();
                crate::menu::style(&ctx);
                crate::menu::nav::hook(&ctx);
                let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
                let mut opened = Opened::default();
                // A pass pressing `keys`, the acts taken up as the server does.
                let mut pass = |round: &mut Round, keys: &[Key]| {
                    let built = viewing(round, 1, &events, &names, &catalogue, menu).unwrap();
                    let mut input = egui::RawInput::default();
                    for &key in keys {
                        for pressed in [true, false] {
                            input.events.push(egui::Event::Key {
                                key,
                                physical_key: None,
                                pressed,
                                repeat: false,
                                modifiers: egui::Modifiers::NONE,
                            });
                        }
                    }
                    let mut done = Default::default();
                    let _ = ctx.run_ui(input, |root| done = show(root.ctx(), &built, &mut opened));
                    let crate::events::menus::Done { acts, .. } = done;
                    for (row, what) in acts {
                        let action = act(round, 1, &act_on(&built, row, what), &catalogue);
                        if let Some(Action::Game(game)) = action {
                            round.game = game;
                        }
                    }
                    built
                };
                let traffic = |round: &Round| round.game.race().unwrap().traffic;
                pass(&mut round, &[]);
                pass(&mut round, &[]);
                // Down past "Leave", "Players drive", "Add AI driver", "Route", "Laps" and
                // "Weather" (no arrows alone).
                for _ in 0..6 {
                    pass(&mut round, &[Key::ArrowDown]);
                }
                pass(&mut round, &[Key::ArrowRight]);
                assert!(traffic(&round), "on");
                let built = pass(&mut round, &[]);
                let add = built.row(rows::ADD_AI).unwrap();
                assert!(!add.enabled);
                assert_eq!(
                    built.row(rows::NO_AI).unwrap().kind,
                    RowKind::Note("Not with traffic.".into())
                );
                pass(&mut round, &[Key::ArrowLeft]);
                assert!(!traffic(&round), "off again: the focus stayed on it");
                // With an AI driver, traffic can't be turned on.
                round.game = Game::Race(Settings {
                    ai: vec![AiDriver { trim: 0 }],
                    ..round.game.race().unwrap().clone()
                });
                let built = pass(&mut round, &[]);
                assert!(!built.row(rows::TRAFFIC).unwrap().enabled);
                assert!(built.row(rows::NO_TRAFFIC).is_some());
            }

            /// Only the host sets the race: the others see its rows greyed out, and who sets
            /// it; the host hands it over with a player's row; adding an AI driver gives it
            /// the start car.
            #[test]
            fn the_host_sets_the_race() {
                let events = crate::events::parse(crate::events::tests::RING).unwrap();
                let catalogue = crate::catalogue::builtin();
                let names = names();
                let round = lobby(vec![1, 2]);
                let theirs = viewing(&round, 2, &events, &names, &catalogue, menu).unwrap();
                assert!(!theirs.row(rows::ROUTE).unwrap().enabled);
                assert!(theirs.row(rows::START).is_none());
                assert_eq!(
                    theirs.row(rows::WHO_SETS).unwrap().kind,
                    RowKind::Note("Anna sets these.".into())
                );
                let ours = viewing(&round, 1, &events, &names, &catalogue, menu).unwrap();
                assert!(ours.row(rows::ROUTE).unwrap().enabled);
                assert!(matches!(
                    &ours.row(player_row(1)).unwrap().kind,
                    RowKind::Info { label, .. } if label == "1. Anna (you)"
                ));
                let hand = act_on(&ours, player_row(2), Act::Press);
                assert_eq!(act(&round, 1, &hand, &catalogue), Some(Action::Host(2)));
                let add = act_on(&ours, rows::ADD_AI, Act::Press);
                let Some(Action::Game(Game::Race(settings))) = act(&round, 1, &add, &catalogue)
                else {
                    panic!("an AI driver added");
                };
                let start = crate::events::ai::start_trim(&catalogue);
                assert_eq!(settings.ai, vec![AiDriver { trim: start }]);
                let start = act_on(&ours, rows::START, Act::Press);
                assert_eq!(act(&round, 1, &start, &catalogue), Some(Action::Start));
            }

            /// The racers are listed in the grid's order, AI drivers among them: the host
            /// has arrows to move each (none past either end; none alone) and "Random"; the others
            /// see the order only. An arrow moves a racer on the grid; "Random" asks the
            /// server to shuffle it.
            #[test]
            fn the_host_orders_the_grid() {
                use crate::events::race::Entrant;
                use crate::events::view::Moves;
                let events = crate::events::parse(crate::events::tests::RING).unwrap();
                let catalogue = crate::catalogue::builtin();
                let names = names();
                let mut round = lobby(vec![1, 2]);
                round.game = Game::Race(Settings {
                    ai: vec![AiDriver { trim: 0 }],
                    ..Settings::default()
                });
                let ai = rows::AI_ROWS;
                let ours = viewing(&round, 1, &events, &names, &catalogue, menu).unwrap();
                let racers: Vec<u16> = (ours.rows.iter())
                    .filter(|row| row.moves.is_some())
                    .map(|row| row.id)
                    .collect();
                assert_eq!(racers, [player_row(1), player_row(2), ai]);
                let moves = |id| ours.row(id).unwrap().moves.unwrap();
                assert_eq!(
                    moves(player_row(1)),
                    Moves {
                        up: false,
                        down: true
                    }
                );
                assert_eq!(
                    moves(ai),
                    Moves {
                        up: true,
                        down: false
                    }
                );
                assert!(matches!(
                    &ours.row(ai).unwrap().kind,
                    RowKind::Choice { label, .. } if label.starts_with("3. ")
                ));
                assert!(ours.row(rows::SHUFFLE).unwrap().enabled);
                let theirs = viewing(&round, 2, &events, &names, &catalogue, menu).unwrap();
                assert!(theirs.rows.iter().all(|row| row.moves.is_none()));
                assert!(!theirs.row(rows::SHUFFLE).unwrap().enabled);
                assert!(matches!(
                    &theirs.row(player_row(2)).unwrap().kind,
                    RowKind::Info { label, .. } if label == "2. Ben (you)"
                ));
                // The AI driver up a place: between Anna and Ben.
                let up = act_on(&ours, ai, Act::Up);
                let Some(Action::Game(Game::Race(settings))) = act(&round, 1, &up, &catalogue)
                else {
                    panic!("moved");
                };
                let order = settings.grid_order(&round.players);
                assert_eq!(
                    order,
                    [Entrant::Player(1), Entrant::Ai(0), Entrant::Player(2)]
                );
                let top = act_on(&ours, player_row(1), Act::Up);
                assert_eq!(act(&round, 1, &top, &catalogue), None, "pole already");
                let random = act_on(&ours, rows::SHUFFLE, Act::Press);
                assert_eq!(act(&round, 1, &random, &catalogue), Some(Action::Shuffle));
            }

            /// The arrows work with the menu's buttons alone: down the list goes down the
            /// racers' up arrows (the host's own row isn't a button), right to the down
            /// arrow, left back to the row (a player's button, an AI driver's car), and
            /// choose moves the racer.
            #[test]
            fn the_arrows_are_reached_with_the_menu_buttons() {
                let events = crate::events::parse(crate::events::tests::RING).unwrap();
                let catalogue = crate::catalogue::builtin();
                let names = names();
                // From the first row (start), `down` times down, then `keys`, then choose:
                // the acts.
                let acts = |down: usize, keys: &[Key]| {
                    let mut round = lobby(vec![1, 2]);
                    round.game = Game::Race(Settings {
                        ai: vec![AiDriver { trim: 0 }],
                        ..Settings::default()
                    });
                    let built = viewing(&round, 1, &events, &names, &catalogue, menu).unwrap();
                    let ctx = egui::Context::default();
                    crate::menu::style(&ctx);
                    crate::menu::nav::hook(&ctx);
                    let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
                    let mut opened = Opened::default();
                    let mut all = Vec::new();
                    let mut pass = |key: Option<Key>| {
                        let mut input = egui::RawInput::default();
                        for pressed in [true, false] {
                            input.events.extend(key.map(|key| egui::Event::Key {
                                key,
                                physical_key: None,
                                pressed,
                                repeat: false,
                                modifiers: egui::Modifiers::NONE,
                            }));
                        }
                        let mut done = Default::default();
                        let _ =
                            ctx.run_ui(input, |root| done = show(root.ctx(), &built, &mut opened));
                        let crate::events::menus::Done { acts, .. } = done;
                        all.extend(acts);
                    };
                    pass(None);
                    pass(None);
                    for _ in 0..down {
                        pass(Some(Key::ArrowDown));
                    }
                    for &key in keys {
                        pass(Some(key));
                    }
                    pass(Some(Key::Enter));
                    all
                };
                let (ben, ai) = (player_row(2), rows::AI_ROWS);
                // Start, leave, "Random", then the up arrows: Anna's (at pole: nothing),
                // Ben's, the AI driver's.
                assert_eq!(acts(2, &[]), [(rows::SHUFFLE, Act::Press)]);
                assert_eq!(acts(3, &[]), []);
                assert_eq!(acts(4, &[]), [(ben, Act::Up)]);
                assert_eq!(acts(5, &[]), [(ai, Act::Up)]);
                assert_eq!(acts(3, &[Key::ArrowRight]), [(player_row(1), Act::Down)]);
                assert_eq!(acts(4, &[Key::ArrowRight]), [(ben, Act::Down)]);
                assert_eq!(acts(4, &[Key::ArrowLeft]), [(ben, Act::Press)]);
                assert!(
                    matches!(acts(5, &[Key::ArrowLeft])[..], [(row, Act::Choose(_))] if row == ai)
                );
            }

            /// On the marker: time trial or race, with the routes.
            #[test]
            fn the_question_is_answered() {
                let events = crate::events::parse(crate::events::tests::RING).unwrap();
                let asker = Asker {
                    event: 0,
                    player: 1,
                    events: &events,
                    here: 2,
                };
                let asked = question(&asker).unwrap();
                assert_eq!(asked.title, "Races");
                assert!(matches!(
                    &asked.row(rows::LOBBY).unwrap().kind,
                    RowKind::Button { label, detail } if label == "Race" && detail == "2 here"
                ));
                assert!(asked.row(rows::RESULT_ROWS).is_some(), "the route");
                let answer = |row| {
                    let act = act_on(&asked, row, Act::Press);
                    crate::events::race::shown::answer(&asker, &act)
                };
                assert_eq!(answer(rows::TRIAL), Some(Action::Trial(0)));
                assert_eq!(answer(rows::LOBBY), Some(Action::Lobby(0)));
                assert_eq!(answer(rows::ABOUT), None);
            }
        }
    }

    /// The window: a race's or time trial's lobby (with the last results and the best
    /// times), the host's to set.
    pub fn menu(viewer: &Viewer) -> Option<Menu> {
        use super::{Entrant, LAPS, clock};
        use crate::events::round::{Game, Outcome, Phase};
        use menus::{called, rows};
        let round = viewer.round;
        let Phase::Lobby { last } = &round.phase else {
            return None;
        };
        let settings = round.game.race()?;
        let event = viewer.event()?;
        let catalogue = viewer.catalogue;
        let trial = matches!(round.game, Game::Trial(_));
        let host = viewer.hosting();
        let route = event.routes.get(usize::from(settings.route));
        let spots = route.map_or(0, |route| route.spots());
        let racers = round.players.len() + settings.ai.len();
        let mut list = Vec::new();
        // How it starts, or why not.
        if trial && round.preparing {
            list.push(Row::note(rows::WAITING, "Preparing the car…"));
        } else if trial {
            list.push(Row::button(rows::START, "Start"));
        } else if !host {
            let text = format!(
                "Waiting for {} to start the race.",
                called(viewer, round.host)
            );
            list.push(Row::note(rows::WAITING, text));
        } else if racers < 2 {
            list.push(Row::note(
                rows::WAITING,
                "Waiting for another racer: anyone stopping on the marker can join, or add \
                 an AI driver.",
            ));
        } else if racers > spots {
            list.push(Row::warning(
                rows::WAITING,
                format!(
                    "{racers} racers, but this route's grid has {spots} spots: pick another \
                     route."
                ),
            ));
        } else if settings.ai.len() > usize::from(round.ai_room) {
            list.push(Row::warning(
                rows::WAITING,
                format!(
                    "Other races have the server's AI drivers: it takes {} now. Remove some, \
                     or wait for a race to end.",
                    round.ai_room
                ),
            ));
        } else if round.preparing {
            list.push(Row::note(rows::WAITING, "Preparing the cars…"));
        } else {
            list.push(Row::button(rows::START, "Start the race"));
        }
        list.push(Row::button(LEAVE, "Leave"));
        if let Some(Outcome::Race(results)) = last {
            list.push(Row::section(rows::RESULTS, &results.route));
            for (i, entry) in results.entries.iter().enumerate() {
                let time = match entry.time {
                    Some(time) => clock(time),
                    None if entry.left => "Left".into(),
                    None => "Didn't finish".into(),
                };
                let best = (entry.best_lap)
                    .map(|lap| format!("   best lap {}", clock(lap)))
                    .unwrap_or_default();
                list.push(Row::info(
                    rows::RESULT_ROWS + i as u16,
                    format!("{}. {}", i + 1, menus::marked(&entry.name, entry.ai)),
                    format!("{time}{best}"),
                ));
            }
        }
        // Only the host sets things.
        let theirs = |rows: Vec<Row>| {
            rows.into_iter().map(move |row| {
                let enabled = row.enabled && host;
                row.enabled(enabled)
            })
        };
        if !trial {
            // The racers in their grid's order, pole first: the host moves them (each
            // AI driver's car and its removal under it).
            list.push(Row::section(rows::RACERS, "Racers (grid order)"));
            let order = settings.grid_order(&round.players);
            let shuffle = Row::button(rows::SHUFFLE, "Random grid order");
            list.push(shuffle.enabled(host && order.len() > 1));
            for (place, &entrant) in order.iter().enumerate() {
                let moves = |row: Row| {
                    if host && order.len() > 1 {
                        row.movable(place > 0, place + 1 < order.len())
                    } else {
                        row
                    }
                };
                match entrant {
                    Entrant::Player(player) => {
                        let id = menus::player_row(player);
                        let name = format!("{}. {}", place + 1, called(viewer, player));
                        list.push(moves(if player == round.host {
                            Row::info(id, name, "sets the race")
                        } else if host {
                            Row::button(id, format!("{name}: let them set it"))
                        } else {
                            Row::info(id, name, "")
                        }));
                    }
                    Entrant::Ai(slot) => {
                        let slot = usize::from(slot);
                        let Some(driver) = settings.ai.get(slot) else {
                            continue;
                        };
                        let name = crate::events::ai::name(slot);
                        let label = format!("{}. {}", place + 1, menus::marked(&name, true));
                        let [car, remove] = menus::ai_rows(slot, *driver, label, catalogue);
                        list.push(moves(car.enabled(host)));
                        list.push(remove.enabled(host));
                    }
                }
            }
            // The players' cars and the AI drivers.
            let mut more = vec![Row::section(rows::CARS, "Cars")];
            let ids = (rows::PLAYERS_DRIVE, rows::LENT);
            menus::players_cars(settings.cars, catalogue, ids, false, &mut more);
            more.push(Row::section(rows::AI, "AI drivers"));
            let why_not = menus::why_no_ai(settings, round, spots);
            more.extend(menus::add_ai_rows((rows::ADD_AI, rows::NO_AI), why_not));
            if !settings.ai.is_empty() {
                let level = usize::from(settings.ai_skill);
                let names = menus::difficulties();
                more.push(Row::choice(rows::DIFFICULTY, "Difficulty", names, level));
            }
            list.extend(theirs(more));
        } else {
            // The car the time trial is driven in.
            list.push(Row::section(rows::CARS, "Car"));
            let ids = (rows::PLAYERS_DRIVE, rows::LENT);
            menus::players_cars(settings.cars, catalogue, ids, true, &mut list);
        }
        // The race's own.
        list.push(Row::section(rows::RACE, "The race"));
        let mut more = Vec::new();
        let names = (event.routes.iter())
            .map(|route| {
                format!(
                    "{} ({}, {:.1} km, {} on the grid)",
                    route.name,
                    route.kind().to_lowercase(),
                    route.length() / 1000.0,
                    route.spots()
                )
            })
            .collect();
        let index = usize::from(settings.route);
        more.push(Row::choice(rows::ROUTE, "Route", names, index));
        if route.is_some_and(|route| route.looped) {
            let laps = (f32::from(LAPS.0), f32::from(LAPS.1), 1.0);
            let value = f32::from(settings.laps);
            more.push(Row::slider(rows::LAPS, "Laps", laps, value, ""));
        }
        more.push(menus::weather_row(rows::WEATHER, settings.weather));
        // AI drivers and traffic are either-or (the server keeps the AI drivers).
        let ai = !settings.ai.is_empty();
        more.push(Row::toggle(rows::TRAFFIC, "Traffic", settings.traffic).enabled(!ai));
        if ai {
            more.push(Row::note(rows::NO_TRAFFIC, "Not with AI drivers."));
        }
        if !trial {
            more.push(Row::toggle(
                rows::COLLIDE,
                "Cars collide",
                settings.collisions,
            ));
            more.push(Row::note(
                rows::COLLIDE_NOTE,
                "Off: the racers' cars pass through each other (drawn see-through); traffic \
                 still counts.",
            ));
            let resets = settings.resets;
            more.push(Row::toggle(rows::RESETS, "Racers can reset (R)", resets));
            more.push(Row::note(
                rows::RESETS_NOTE,
                "A helicopter carries the car back to the last gate passed: it takes a while.",
            ));
        }
        list.extend(theirs(more));
        if !host {
            let text = format!("{} sets these.", called(viewer, round.host));
            list.push(Row::note(rows::WHO_SETS, text));
        }
        if !round.best.is_empty() {
            let what = match route {
                Some(route) if route.looped => "Best laps",
                _ => "Best times",
            };
            list.push(Row::section(rows::BEST, format!("{what} (time trials)")));
            for (i, best) in round.best.iter().enumerate() {
                let label = format!("{}. {} ({})", i + 1, best.name, best.car);
                let id = rows::BEST_ROWS + i as u16;
                list.push(Row::info(id, label, clock(best.time)));
            }
        }
        let title = format!("{} ({})", event.name, round.game.title());
        Some(Menu::new(menus::LOBBY, title, menus::WIDTH, list))
    }

    /// What a player stopped on a race's marker, in no round, is asked: time trial or
    /// race (with how many are in rounds there).
    pub fn question(asker: &crate::events::views::Asker) -> Option<Menu> {
        use menus::rows;
        let event = asker.event()?;
        let here = match asker.here {
            0 => "open a lobby".to_string(),
            here => format!("{here} here"),
        };
        let mut list = vec![
            Row::button_with(rows::TRIAL, "Time trial", "on your own"),
            Row::button_with(rows::LOBBY, "Race", here),
            Row::button(LEAVE, "Leave"),
            Row::note(
                rows::ABOUT,
                "A time trial is against the clock; in a race, whoever opens the lobby sets \
                 the race.",
            ),
            Row::section(rows::ROUTES, "Routes"),
        ];
        for (i, route) in event.routes.iter().enumerate() {
            list.push(Row::info(
                rows::RESULT_ROWS + i as u16,
                &route.name,
                format!(
                    "{}, {:.1} km, {} on the grid",
                    route.kind(),
                    route.length() / 1000.0,
                    route.spots()
                ),
            ));
        }
        let width = menus::QUESTION_WIDTH;
        Some(Menu::new(menus::QUESTION, &event.name, width, list))
    }

    /// What the answer to the question asks: a time trial, or into the race's lobby.
    pub fn answer(asker: &crate::events::views::Asker, act: &MenuAct) -> Option<Action> {
        use menus::{QUESTION, rows};
        match (act.menu, act.row, act.act) {
            (QUESTION, rows::TRIAL, Act::Press) => Some(Action::Trial(asker.event)),
            (QUESTION, rows::LOBBY, Act::Press) => Some(Action::Lobby(asker.event)),
            _ => None,
        }
    }

    /// Rows for the central menu while it runs: what it is, and starting a time trial
    /// again.
    pub fn central(viewer: &Viewer) -> Vec<Row> {
        use crate::events::round::Game;
        use menus::rows;
        let round = viewer.round;
        if !round.running() {
            return Vec::new();
        }
        let mut list = vec![Row::section(rows::RACE, round.game.title())];
        if matches!(round.game, Game::Trial(_)) {
            list.push(Row::button(rows::START, "Start the time trial again"));
        }
        list
    }

    /// What `player`'s act in the lobby (or the central menu) asks: start (a time trial
    /// again), hand over setting the race, the grid in a random order, or the settings
    /// changed (a racer moved on the grid too; the server checks it's the host's to do).
    pub fn act(
        round: &Round,
        _player: PlayerId,
        act: &MenuAct,
        catalogue: &crate::catalogue::Shared,
    ) -> Option<Action> {
        use super::{AiDriver, Entrant};
        use crate::events::round::Game;
        use menus::rows;
        if act.menu == CENTRAL {
            let restart = (act.row, act.act) == (rows::START, Act::Press);
            return restart.then_some(Action::Restart);
        }
        if act.menu != menus::LOBBY {
            return None;
        }
        let mut settings = round.game.race()?.clone();
        match (act.row, act.act) {
            (rows::START, Act::Press) => return Some(Action::Start),
            (rows::SHUFFLE, Act::Press) => return Some(Action::Shuffle),
            (row, act @ (Act::Up | Act::Down)) => {
                let entrant = if (rows::AI_ROWS..rows::RESULT_ROWS).contains(&row) {
                    Entrant::Ai(u8::try_from((row - rows::AI_ROWS) / 2).ok()?)
                } else {
                    let player = round.players.iter().find(|&&p| menus::player_row(p) == row);
                    Entrant::Player(*player?)
                };
                if !settings.move_entrant(&round.players, entrant, act == Act::Up) {
                    return None;
                }
            }
            (rows::PLAYERS_DRIVE, Act::Choose(i)) => settings.cars = menus::cars_chosen(i),
            (rows::ADD_AI, Act::Press) => settings.ai.push(AiDriver {
                trim: settings.new_ai_trim(crate::events::ai::start_trim(catalogue)),
            }),
            (rows::DIFFICULTY, Act::Choose(i)) => settings.ai_skill = i as u8,
            (rows::ROUTE, Act::Choose(i)) => settings.route = i as u8,
            (rows::LAPS, Act::Slide(laps)) => settings.laps = laps.round() as u8,
            (rows::TRAFFIC, Act::Toggle(on)) => settings.traffic = on,
            (rows::WEATHER, Act::Choose(i)) => settings.weather = menus::weather_chosen(i)?,
            (rows::COLLIDE, Act::Toggle(on)) => settings.collisions = on,
            (rows::RESETS, Act::Toggle(on)) => settings.resets = on,
            (row, act) if (rows::AI_ROWS..rows::RESULT_ROWS).contains(&row) => {
                match menus::ai_act(row, act, settings.ai.len())? {
                    menus::AiAct::Drives(slot, trim) => settings.ai[slot].trim = trim,
                    menus::AiAct::Remove(slot) => settings.remove_ai(slot),
                }
            }
            (row, Act::Press) => {
                let other = (round.players.iter()).find(|&&p| menus::player_row(p) == row)?;
                return Some(Action::Host(*other));
            }
            _ => return None,
        }
        Some(Action::Game(round.game.with(&Game::Race(settings))?))
    }

    // The rules, the bar and the sounds.

    /// What the round changes about playing: while it runs, in a world of its own, held
    /// for the countdown, the others ghosts in a race without contact.
    pub fn rules(viewer: &Viewer) -> Rules {
        use crate::events::round::Game;
        let trial = matches!(viewer.round.game, Game::Trial(_));
        let (Some(start), Some(settings)) = (viewer.start(), viewer.round.game.race()) else {
            return Rules {
                leave: Some("Leave".into()),
                ..Rules::default()
            };
        };
        Rules {
            held_until: Some(Time::server(start + super::COUNTDOWN)),
            ghost_players: !trial && !settings.collisions,
            private: true,
            leave: Some(
                if trial {
                    "Stop the time trial"
                } else {
                    "Leave the race"
                }
                .into(),
            ),
        }
    }

    /// The bar's colours: the countdown's, "Go!" and the next gate's, a finish's, the
    /// wrong way's.
    const COUNTDOWN_RED: Rgba = Rgba::rgb(255, 80, 60);
    const GO_GREEN: Rgba = Rgba::rgb(80, 255, 80);
    const GOLD: Rgba = Rgba::rgb(255, 210, 40);
    const WRONG_RED: Rgba = Rgba::rgb(255, 0, 0);
    /// "Go!" stays this long after the countdown (s).
    const GO_SHOWN: f64 = 1.5;

    /// The bar while it runs: the countdown and "Go!", the route, then a finish and the
    /// wait for the others, or the lap, place and clock, the laps' times, the gap to the
    /// one ahead, the next gate (an arrow, how far), "Wrong way!". (Starting a time trial
    /// again and leaving are the central menu's rows.)
    pub fn hud(viewer: &Viewer) -> Vec<HudLine> {
        use crate::events::race::{COUNTDOWN, clock};
        use crate::events::round::Game;
        let (Some(start), Some(course), Some(standing)) =
            (viewer.start(), viewer.course, viewer.round.standing())
        else {
            return Vec::new();
        };
        let Some(me) = standing.racers.iter().find(|r| r.player == viewer.player) else {
            return Vec::new();
        };
        let trial = matches!(viewer.round.game, Game::Trial(_));
        let white = Rgba::WHITE;
        let go = start + COUNTDOWN;
        let mut lines = Vec::new();
        // The countdown ("Get ready", 3, 2, 1), and "Go!".
        if viewer.now < go + GO_SHOWN {
            let counted = Time::server(go - 3.0);
            lines.push(HudLine::text("Get ready", COUNTDOWN_RED, 40.0).until(counted));
            let timer = Piece::timer(
                Time::server(go),
                true,
                TimerFormat::Seconds,
                COUNTDOWN_RED,
                40.0,
            );
            lines.push((HudLine::new(vec![timer]).from(counted)).until(Time::server(go)));
            if me.finished.is_none() {
                let shown = HudLine::text("Go!", GO_GREEN, 40.0).from(Time::server(go));
                lines.push(shown.until(Time::server(go + GO_SHOWN)));
            }
        }
        let name = route(viewer).map_or_else(String::new, |route| route.name.clone());
        lines.push(HudLine::text(name, white, 16.0));
        let order = standing.order();
        let place = order
            .iter()
            .position(|&i| standing.racers[i].player == viewer.player);
        let passed = usize::from(me.gates);
        let total = course.total();
        if let Some(time) = me.finished {
            let text = match place {
                Some(place) if !trial => format!("Finished {}. in {}", place + 1, clock(time)),
                _ => format!("Finished in {}", clock(time)),
            };
            lines.push(HudLine::text(text, GOLD, 24.0));
            if let Some(closes) = standing.closes {
                let left = Time::server(closes);
                lines.push(HudLine::new(vec![
                    Piece::text("Waiting for the others: ", white, 16.0),
                    Piece::timer(left, true, TimerFormat::Minutes, white, 16.0),
                ]));
            }
        } else {
            // Lap, place, the clock.
            let mut top = Vec::new();
            if course.looped {
                let lap = (passed / course.gates.len() + 1).min(usize::from(course.laps));
                top.push(format!("Lap {lap}/{}", course.laps));
            }
            if !trial {
                let n = standing.racers.len();
                top.push(format!("{}. of {n}", place.map_or(0, |p| p + 1)));
            }
            let mut pieces: Vec<Piece> = top
                .into_iter()
                .map(|text| Piece::text(format!("{text}    "), white, 22.0))
                .collect();
            let timer = Piece::timer(Time::server(go), false, TimerFormat::Tenths, white, 22.0);
            pieces.push(timer);
            lines.push(HudLine::new(pieces));
            // Laps' times.
            if let (true, Some(last)) = (course.looped, me.laps.last()) {
                let best = clock(me.best_lap().unwrap_or_default());
                let text = format!("Last lap {}    Best {best}", clock(*last));
                lines.push(HudLine::text(text, white, 16.0));
            }
            // The gap to the one ahead, at the last gate we both passed.
            let ahead = (place.filter(|&p| p > 0 && !trial && passed > 0))
                .map(|p| &standing.racers[order[p - 1]]);
            if let Some(ahead) = ahead
                && let Some(theirs) = viewer.gate_times.get(&(ahead.player, me.gates))
            {
                let gap = (me.at - theirs).max(0.0);
                let who = menus::marked(&ahead.name, ahead.ai);
                lines.push(HudLine::text(
                    format!("{who} ahead by {gap:.1} s"),
                    white,
                    16.0,
                ));
            }
            // The next gate: which way, how far.
            if passed < total {
                let to = Target::Point(course.next(passed).point);
                let arrow = PieceKind::Arrow { to: to.clone() };
                lines.push(HudLine::new(vec![Piece::new(arrow, GO_GREEN, 26.0)]));
                let what = if passed + 1 == total {
                    "Finish"
                } else {
                    "Next gate"
                };
                let n = course.gates.len();
                let distance = PieceKind::Distance {
                    to,
                    steps: Vec::new(),
                    colors: Vec::new(),
                };
                lines.push(HudLine::new(vec![
                    Piece::text(format!("{what} "), GO_GREEN, 16.0),
                    Piece::new(distance, GO_GREEN, 16.0),
                    Piece::text(format!("    Gates {}/{n}", passed % n), GO_GREEN, 16.0),
                ]));
            }
            if viewer.wrong_way {
                lines.push(HudLine::text("Wrong way!", WRONG_RED, 28.0));
            }
        }
        lines
    }

    /// Sounds at their times: the countdown's 3, 2, 1 and the chord at the green.
    pub fn cues(viewer: &Viewer) -> Vec<Cue> {
        let (Some(start), Some(_)) = (viewer.start(), viewer.round.game.race()) else {
            return Vec::new();
        };
        let go = start + super::COUNTDOWN;
        let beat = |before: f64, sound| Cue {
            at: Time::server(go - before),
            sound,
        };
        vec![
            beat(3.0, Sound::Count),
            beat(2.0, Sound::Count),
            beat(1.0, Sound::Count),
            beat(0.0, Sound::Go),
        ]
    }

    // The world and the map.

    /// Gates shown ahead: the next and this many more.
    pub const GATES_AHEAD: usize = 2;
    /// The gates' banners: the next one's, the ones after it, the finish's (alpha too).
    pub const NEXT_GATE: Rgba = Rgba::rgb(80, 255, 80).with_alpha(217);
    pub const LATER_GATE: Rgba = Rgba::WHITE.with_alpha(102);
    pub const FINISH_GATE: Rgba = Rgba::rgb(255, 210, 40).with_alpha(230);
    /// The gates' ids: this and the gate's place in a lap (the barriers' are their places in
    /// the route's list, from 0).
    pub const GATE_IDS: u16 = 0x8000;
    /// The route on the map: its colour and width, the next gate's colour, the barriers'
    /// colour and radius (points).
    pub const ROUTE_COLOR: Rgba = Rgba::rgb(60, 200, 255);
    const ROUTE_WIDTH: f32 = 4.0;
    const NEXT_COLOR: Rgba = Rgba::rgb(80, 255, 80);
    const BARRIER_COLOR: Rgba = Rgba::rgb(230, 30, 30);
    const BARRIER_MARK: f32 = 3.5;
    /// The route's line on the map is this near the route's (m): what the map needs.
    pub const MAP_TOLERANCE: f32 = 1.0;

    /// How many gates `viewer.player` has passed in the race under way, if one is.
    fn passed(viewer: &Viewer) -> Option<usize> {
        let standing = viewer.round.standing()?;
        let racer = standing.racers.iter().find(|r| r.player == viewer.player);
        Some(racer.map_or(0, |racer| usize::from(racer.gates)))
    }

    /// The route picked (in the lobby or under way).
    fn route<'a>(viewer: &Viewer<'a>) -> Option<&'a crate::events::race::Route> {
        let settings = viewer.round.game.race()?;
        let event = viewer.events.get(usize::from(viewer.round.event))?;
        event.routes.get(usize::from(settings.route))
    }

    /// Things in the world (the round's realm): while the race runs, the gates (the next
    /// lit, the two after white, the finish yellow; the rest and those passed left out)
    /// and every barrier of the route.
    pub fn objects(viewer: &Viewer) -> Vec<Object> {
        let (Some(course), Some(passed)) = (viewer.course, passed(viewer)) else {
            return Vec::new();
        };
        let n = course.gates.len();
        let total = course.total();
        let gates = (course.gates.iter().enumerate()).filter_map(|(i, gate)| {
            // How many gates ahead this one is (0: the next).
            let ahead = (i + n - passed % n) % n;
            if ahead > GATES_AHEAD || passed + ahead >= total {
                return None;
            }
            let color = if passed + ahead + 1 == total {
                FINISH_GATE
            } else if ahead == 0 {
                NEXT_GATE
            } else {
                LATER_GATE
            };
            Some(Object {
                id: GATE_IDS + i as u16,
                kind: ObjectKind::Gate {
                    at: gate.point,
                    forward: gate.forward,
                    width: gate.width,
                    color,
                },
            })
        });
        let room = MOST_OBJECTS - (GATES_AHEAD + 1);
        let barriers = (course.barriers.iter().take(room).enumerate()).map(|(i, barrier)| Object {
            id: i as u16,
            kind: ObjectKind::Barrier {
                at: barrier.at,
                out: barrier.out,
                width: barrier.width,
            },
        });
        barriers.chain(gates).collect()
    }

    /// Marks on the map: the route picked (in the lobby too) and its barriers as small red
    /// dots; the next gate while the race runs.
    pub fn marks(viewer: &Viewer) -> Vec<MapMark> {
        let Some(route) = route(viewer) else {
            return Vec::new();
        };
        let mut marks = Vec::new();
        if route.line.len() >= 2 {
            let kept = crate::road_graph::simplify(&route.line, MAP_TOLERANCE, &[]);
            marks.push(MapMark::Line {
                points: kept.into_iter().map(|i| route.line[i]).collect(),
                color: ROUTE_COLOR,
                width: ROUTE_WIDTH,
            });
        }
        let next = (viewer.course.zip(passed(viewer)))
            .filter(|(course, passed)| *passed < course.total())
            .map(|(course, passed)| MapMark::Point {
                at: course.next(passed).point,
                color: NEXT_COLOR,
                label: "Next gate".into(),
                radius: 6.0,
            });
        let room = MOST_MARKS - 2;
        let barriers = (route.barriers.iter().take(room)).map(|barrier| MapMark::Point {
            at: barrier.at,
            color: BARRIER_COLOR,
            label: String::new(),
            radius: BARRIER_MARK,
        });
        marks.extend(barriers);
        marks.extend(next);
        marks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square loop, 400 m a side, on a 6 m road, its checkpoints in the middle of each
    /// side (the first on the north side, going east), two grid spots before the first.
    pub fn square() -> Route {
        let line = vec![
            Vec2::new(200.0, 0.0),
            Vec2::new(400.0, 0.0),
            Vec2::new(400.0, 200.0),
            Vec2::new(400.0, 400.0),
            Vec2::new(200.0, 400.0),
            Vec2::new(0.0, 400.0),
            Vec2::new(0.0, 200.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(200.0, 0.0),
        ];
        Route {
            name: "Square".into(),
            looped: true,
            grid: vec![
                GridSpot {
                    at: Vec2::new(190.0, 1.5),
                    heading: 90.0,
                },
                GridSpot {
                    at: Vec2::new(184.0, -1.5),
                    heading: 90.0,
                },
            ],
            checkpoints: vec![line[0], line[2], line[4], line[6]],
            widths: vec![6.0; line.len()],
            marks: vec![0, 2, 4, 6, 8],
            barriers: Vec::new(),
            placed: Vec::new(),
            open: Vec::new(),
            line,
        }
    }

    #[test]
    fn a_loops_gates_are_its_checkpoints_the_first_last() {
        let route = square();
        let course = Course::new(&route, 2);
        assert_eq!(course.length(), 1600.0);
        let s: Vec<f32> = course.gates.iter().map(|g| g.s).collect();
        assert_eq!(
            s,
            [400.0, 800.0, 1200.0, 1600.0],
            "the lap ends at the first"
        );
        assert_eq!(course.gates[3].point, route.checkpoints[0]);
        assert_eq!(course.total(), 8);
        assert!(course.ends_lap(4) && !course.ends_lap(3));
        // Each faces the way the road goes there: the first east, the second south.
        assert!(course.gates[3].forward.distance(Vec2::X) < 1e-5);
        assert!(course.gates[0].forward.distance(Vec2::Y) < 1e-5);
        // Crossed forwards only, and within its reach.
        let gate = course.gates[0];
        let side = Vec2::new(-gate.forward.y, gate.forward.x);
        let (behind, ahead) = (gate.point - gate.forward, gate.point + gate.forward);
        assert!(gate.crossed(behind, ahead));
        assert!(!gate.crossed(ahead, behind));
        assert!(gate.crossed(behind + side * 8.0, ahead + side * 8.0));
        assert!(!gate.crossed(behind + side * 10.0, ahead + side * 10.0));
    }

    #[test]
    fn a_sprints_gates_are_all_its_checkpoints() {
        let mut route = square();
        route.looped = false;
        route.line.pop();
        route.widths.pop();
        route.marks.pop();
        let course = Course::new(&route, 3);
        assert_eq!(course.laps, 1);
        let s: Vec<f32> = course.gates.iter().map(|g| g.s).collect();
        assert_eq!(s, [0.0, 400.0, 800.0, 1200.0]);
        // At an end, the gate faces along the line's end.
        assert!(course.gates[0].forward.distance(Vec2::X) < 1e-5);
    }

    #[test]
    fn the_grid_is_the_routes_pole_first() {
        let mut route = square();
        route.grid.reverse();
        order_grid(&mut route.grid, route.checkpoints[0]);
        assert_eq!(
            route.grid,
            square().grid,
            "pole is nearest the first checkpoint"
        );
        let course = Course::new(&route, 1);
        let (pole, yaw) = course.grid(0);
        assert_eq!(pole, Vec2::new(190.0, 1.5));
        // East: yaw -90°.
        assert!((yaw + std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert_eq!(course.reset_spot(0, 1).0, Vec2::new(184.0, -1.5));
        // Past a gate, R puts the car right of the road's middle there.
        let (back, _) = course.reset_spot(1, 1);
        assert!((back - Vec2::new(398.5, 200.0)).length() < 1e-4, "{back}");
        let heading = GridSpot::heading_of(Vec2::new(0.0, 1.0));
        assert!((heading - 180.0).abs() < 1e-4);
    }

    #[test]
    fn the_standing_orders_finishers_then_progress() {
        let racer = |player, gates, at, finished, left| Racer {
            player,
            name: format!("{player}"),
            gates,
            at,
            laps: Vec::new(),
            finished,
            left,
            ai: false,
        };
        let standing = Standing {
            racers: vec![
                racer(1, 5, 30.0, None, false),
                racer(2, 9, 50.0, Some(80.0), false),
                racer(3, 5, 29.0, None, false),
                racer(4, 9, 49.0, None, true),
                racer(5, 9, 55.0, Some(75.0), false),
            ],
            closes: None,
        };
        assert_eq!(standing.order(), [4, 1, 2, 0, 3]);
        assert_eq!(clock(83.46), "1:23.5");
    }

    /// A round's weather reads back as the menu's choice shows it: "Current weather" the
    /// world's, then each state held; nothing past them.
    #[test]
    fn the_weather_chosen_is_the_one_shown() {
        use crate::events::view::RowKind;
        use crate::weather::Kind;
        use shown::menus::{weather_chosen, weather_row};
        let all = std::iter::once(Source::World).chain(Kind::ALL.map(Source::Fixed));
        for source in all {
            let RowKind::Choice { options, index, .. } = weather_row(1, source).kind else {
                panic!("a choice");
            };
            assert_eq!(options.len(), 1 + Kind::ALL.len());
            assert_eq!(weather_chosen(index), Some(source));
        }
        assert_eq!(weather_chosen(1 + Kind::ALL.len() as u16), None);
    }

    /// A new AI driver drives the players' trim when they're lent one, else the start
    /// car; trims the catalogue hasn't got are the start car's.
    #[test]
    fn ai_drivers_and_players_get_known_trims() {
        let mut settings = Settings::default();
        assert_eq!(settings.new_ai_trim(3), 3);
        settings.cars = Cars::Trim(5);
        assert_eq!(settings.new_ai_trim(3), 5);
        settings.ai = vec![AiDriver { trim: 9 }, AiDriver { trim: 1 }];
        settings.cars = Cars::Trim(8);
        settings.clamp_ai(16, 8, 3);
        assert_eq!(settings.ai, [AiDriver { trim: 3 }, AiDriver { trim: 1 }]);
        assert_eq!(settings.cars, Cars::Trim(3));
    }

    /// AI drivers and traffic are either-or: with both, the AI drivers stay; with none
    /// left (the grid full), traffic stays as asked.
    #[test]
    fn ai_drivers_turn_traffic_off() {
        let mut settings = Settings {
            traffic: true,
            ai: vec![AiDriver { trim: 0 }],
            ..Settings::default()
        };
        settings.clamp_ai(16, 8, 3);
        assert!(!settings.traffic);
        assert_eq!(settings.ai.len(), 1);
        settings.traffic = true;
        settings.clamp_ai(0, 8, 3);
        assert!(settings.traffic && settings.ai.is_empty());
    }

    /// The grid's order: by default the players as they came, then the AI drivers; the
    /// host's once moved, who comes since at the bottom, who's gone out of it; an AI
    /// driver removed keeps the others' places; nothing moves past either end.
    #[test]
    fn the_grid_is_in_the_hosts_order() {
        use Entrant::{Ai, Player};
        let mut settings = Settings {
            ai: vec![AiDriver { trim: 0 }; 2],
            ..Settings::default()
        };
        assert_eq!(
            settings.grid_order(&[7, 3]),
            [Player(7), Player(3), Ai(0), Ai(1)]
        );
        assert!(!settings.move_entrant(&[7, 3], Player(7), true), "pole");
        assert!(!settings.move_entrant(&[7, 3], Ai(1), false), "last");
        assert_eq!(settings.grid, None);
        assert!(settings.move_entrant(&[7, 3], Ai(1), true));
        assert!(settings.move_entrant(&[7, 3], Ai(1), true));
        assert_eq!(
            settings.grid_order(&[7, 3]),
            [Player(7), Ai(1), Player(3), Ai(0)]
        );
        // Player 5 comes, 7 leaves: 5 at the bottom, everyone else up a place.
        assert_eq!(
            settings.grid_order(&[3, 5]),
            [Ai(1), Player(3), Ai(0), Player(5)]
        );
        // The first AI driver removed: the second (now the first in the list) stays put.
        settings.remove_ai(0);
        assert_eq!(settings.grid_order(&[7, 3]), [Player(7), Ai(0), Player(3)]);
    }

    /// "Random" puts the grid in an order of the seed's: the same seed the same order,
    /// every racer once.
    #[test]
    fn a_random_grid_follows_its_seed() {
        let players = [1, 2, 3, 4, 5];
        let settings = Settings {
            ai: vec![AiDriver { trim: 0 }; 3],
            ..Settings::default()
        };
        let shuffled = |seed| {
            let mut settings = settings.clone();
            settings.shuffle(&players, seed);
            settings.grid.unwrap()
        };
        assert_eq!(shuffled(42), shuffled(42));
        let orders: Vec<_> = (0..8).map(shuffled).collect();
        assert!(orders.iter().any(|order| *order != orders[0]), "{orders:?}");
        let mut sorted = shuffled(42);
        let mut all = settings.grid_order(&players);
        let key = |e: &Entrant| format!("{e:?}");
        sorted.sort_by_key(key);
        all.sort_by_key(key);
        assert_eq!(sorted, all);
        assert_ne!(shuffled(42), settings.grid_order(&players));
    }
}

#[cfg(test)]
mod shown_tests {
    use std::collections::HashMap;

    use super::shown::*;
    use super::*;
    use crate::events::round::{Game, Phase, Play, Round};
    use crate::events::view::{MapMark, ObjectKind, Rgba, View};
    use crate::events::views::{Viewer, view_of};
    use crate::events::{Event, EventKind};

    /// A race on its event's first route under way, `passed` gates passed by player 1.
    fn running(laps: u8, passed: u16) -> Round {
        Round {
            event: 0,
            players: vec![1],
            host: 1,
            game: Game::Race(Settings {
                laps,
                ..Settings::default()
            }),
            phase: Phase::Running {
                start: 100.0,
                play: Play::Race(Standing {
                    racers: vec![Racer {
                        player: 1,
                        name: "Anna".into(),
                        gates: passed,
                        at: 100.0,
                        laps: Vec::new(),
                        finished: None,
                        left: false,
                        ai: false,
                    }],
                    closes: None,
                }),
            },
            best: Vec::new(),
            grid: Vec::new(),
            ai_room: 0,
            preparing: false,
        }
    }

    /// Player 1's view of `round` on `events`.
    fn view(round: &Round, events: &[Event], course: Option<&Course>) -> View {
        let catalogue = crate::catalogue::builtin();
        view_of(&Viewer {
            round,
            player: 1,
            now: 110.0,
            events,
            course,
            strip: None,
            gate_times: &HashMap::new(),
            wrong_way: false,
            bots: &[],
            names: &HashMap::new(),
            cars: &HashMap::new(),
            catalogue: &catalogue,
        })
    }

    fn square_event() -> Vec<Event> {
        vec![Event {
            kind: EventKind::Race,
            look: EventKind::Race.look(),
            name: "Square".into(),
            at: Vec2::ZERO,
            heading: 0.0,
            routes: vec![tests::square()],
            start: None,
            strip: None,
            area: None,
            starts: Vec::new(),
        }]
    }

    /// The next gate lit, the two after it white, the finish yellow, the rest and those
    /// passed left out; a gate keeps its id as it changes from white to lit.
    #[test]
    fn the_gates_look_by_how_far_we_are() {
        let events = square_event();
        let course = Course::new(&events[0].routes[0], 2);
        assert_eq!(course.gates.len(), 4);
        let gates = |passed: u16| -> Vec<(u16, Rgba)> {
            let view = view(&running(2, passed), &events, Some(&course));
            (view.objects.iter())
                .filter_map(|object| match object.kind {
                    ObjectKind::Gate { color, .. } => Some((object.id - GATE_IDS, color)),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(gates(0), [(0, NEXT_GATE), (1, LATER_GATE), (2, LATER_GATE)]);
        assert_eq!(gates(1), [(1, NEXT_GATE), (2, LATER_GATE), (3, LATER_GATE)]);
        // Round the lap: the first again.
        assert_eq!(gates(3), [(0, LATER_GATE), (1, LATER_GATE), (3, NEXT_GATE)]);
        // The last lap: the finish (the lap's last gate) yellow, nothing past it.
        assert_eq!(gates(6), [(2, NEXT_GATE), (3, FINISH_GATE)]);
        assert_eq!(gates(7), [(3, FINISH_GATE)]);
        assert_eq!(gates(8), []);
        // Not running: no gates.
        let mut lobby = running(2, 0);
        lobby.phase = Phase::Lobby { last: None };
        assert!(view(&lobby, &events, None).objects.is_empty());
    }

    /// The route on the map (in the lobby too), the next gate while it runs.
    #[test]
    fn the_map_shows_the_route_and_the_next_gate() {
        let events = square_event();
        let course = Course::new(&events[0].routes[0], 2);
        let marks = view(&running(2, 1), &events, Some(&course)).marks;
        let MapMark::Line { points, color, .. } = &marks[0] else {
            panic!("{marks:?}");
        };
        assert_eq!(*color, ROUTE_COLOR);
        // Its ends and the square's corners: the points along its sides left out.
        assert_eq!(points.len(), 6);
        assert!(matches!(
            &marks[1],
            MapMark::Point { at, label, .. } if *at == course.gates[1].point && label == "Next gate"
        ));
        let mut lobby = running(2, 0);
        lobby.phase = Phase::Lobby { last: None };
        assert_eq!(view(&lobby, &events, None).marks.len(), 1);
    }

    /// What the bar says at `t` on every clock (lines that say nothing, an arrow's, left
    /// out), the view built at `now` with these gate times and the wrong way or not.
    fn bar_at(
        round: &Round,
        course: &Course,
        (now, t): (f64, f64),
        gate_times: &HashMap<(u32, u16), f64>,
        wrong_way: bool,
    ) -> Vec<String> {
        let events = square_event();
        let catalogue = crate::catalogue::builtin();
        let names = HashMap::from([(1, "Anna".to_string()), (2, "Ben".to_string())]);
        let view = view_of(&Viewer {
            round,
            player: 1,
            now,
            events: &events,
            course: Some(course),
            strip: None,
            gate_times,
            wrong_way,
            bots: &[],
            names: &names,
            cars: &HashMap::new(),
            catalogue: &catalogue,
        });
        (view.hud.iter())
            .filter_map(|line| line.text_at(t))
            .filter(|text| !text.is_empty())
            .collect()
    }

    /// The bar through a race: the countdown and "Go!" (on the server's clock), the lap,
    /// place and clock, the next gate, the gap to the one ahead, the wrong way, a finish
    /// and the wait for the others; a time trial's; the countdown's sounds.
    #[test]
    fn the_bar_says_how_the_race_goes() {
        use crate::events::view::{Clock, Sound};
        let events = square_event();
        let course = Course::new(&events[0].routes[0], 2);
        let none = HashMap::new();
        let round = running(2, 1);
        let at = |now, t| bar_at(&round, &course, (now, t), &none, false);
        let top = |clock: &str| format!("Lap 1/2    1. of 1    {clock}");
        let gate = "Next gate ? m    Gates 1/4".to_string();
        assert_eq!(
            at(101.0, 101.0),
            [
                "Get ready".into(),
                "Square".into(),
                top("0:00.0"),
                gate.clone()
            ]
        );
        assert_eq!(at(101.0, 103.0)[0], "2");
        assert_eq!(
            at(101.0, 105.5)[..3],
            ["Go!".into(), "Square".into(), top("0:00.5")]
        );
        assert_eq!(at(110.0, 110.0), ["Square".into(), top("0:05.0"), gate]);
        let wrong = bar_at(&round, &course, (110.0, 110.0), &none, true);
        assert_eq!(wrong[3], "Wrong way!");
        // Behind Ben at the second gate.
        let mut behind = running(2, 2);
        let Phase::Running {
            play: Play::Race(standing),
            ..
        } = &mut behind.phase
        else {
            unreachable!()
        };
        standing.racers[0].at = 121.5;
        let mut ben = standing.racers[0].clone();
        (ben.player, ben.name, ben.gates, ben.at) = (2, "Ben".into(), 3, 125.0);
        standing.racers.push(ben);
        behind.players.push(2);
        let gates = HashMap::from([((2, 2), 120.0), ((2, 3), 125.0), ((1, 2), 121.5)]);
        let said = bar_at(&behind, &course, (130.0, 130.0), &gates, false);
        assert_eq!(said[1], "Lap 1/2    2. of 2    0:25.0");
        assert_eq!(said[2], "Ben ahead by 1.5 s");
        // Through, waiting for the others.
        let mut through = running(2, 8);
        let Phase::Running {
            play: Play::Race(standing),
            ..
        } = &mut through.phase
        else {
            unreachable!()
        };
        standing.racers[0].finished = Some(83.4);
        standing.closes = Some(160.0);
        assert_eq!(
            bar_at(&through, &course, (110.0, 110.0), &none, false),
            [
                "Square",
                "Finished 1. in 1:23.4",
                "Waiting for the others: 0:50",
            ]
        );
        // A time trial: no place, and no buttons: starting again and stopping are the
        // central menu's rows.
        let mut trial = running(2, 1);
        trial.game = Game::Trial(trial.game.race().unwrap().clone());
        let said = bar_at(&trial, &course, (110.0, 110.0), &none, false);
        assert_eq!(said[1], "Lap 1/2    0:05.0");
        assert_eq!(said.last().unwrap(), "Next gate ? m    Gates 1/4");
        let shown = view(&trial, &events, Some(&course));
        assert!(shown.central.iter().any(|row| row.id == menus::rows::START));
        assert_eq!(shown.rules.leave.as_deref(), Some("Stop the time trial"));
        let cues: Vec<(f64, Clock, Sound)> = (view(&round, &events, Some(&course)).cues.iter())
            .map(|cue| (cue.at.at, cue.at.clock, cue.sound))
            .collect();
        assert_eq!(
            cues,
            [
                (102.0, Clock::Server, Sound::Count),
                (103.0, Clock::Server, Sound::Count),
                (104.0, Clock::Server, Sound::Count),
                (105.0, Clock::Server, Sound::Go)
            ]
        );
    }

    /// Going against the course near the line is the wrong way; off it (on the way from
    /// the grid), slowly, or along it isn't.
    #[test]
    fn the_wrong_way_is_against_the_course_near_it() {
        let events = square_event();
        let course = Course::new(&events[0].routes[0], 2);
        // On the second side (z rising), between the first gate and the second.
        let (p, back) = (Vec2::new(398.0, 300.0), Vec2::new(0.0, -10.0));
        assert!(wrong_way(&course, 1, p, back));
        assert!(!wrong_way(&course, 1, p, -back));
        assert!(!wrong_way(&course, 1, p, back * 0.2));
        assert!(!wrong_way(&course, 1, Vec2::new(460.0, 300.0), back));
        assert!(!wrong_way(&course, course.total(), p, back));
    }

    /// The repo's routes and the RING: every barrier in the world and on the map, the
    /// map's line within its tolerance of the route's; the view stays small enough to be
    /// sent whole on every gate.
    #[test]
    fn a_routes_view_is_small() {
        use crate::net::wire::encode;
        let terrain = crate::terrain::Terrain::baked();
        let list = format!("{}\n{}", crate::events::LIST, crate::events::tests::RING);
        let mut events = crate::events::parse(&list).unwrap();
        crate::events::resolve(&mut events, &terrain).unwrap();
        for (e, event) in events.iter().enumerate() {
            for (r, route) in event.routes.iter().enumerate() {
                let course = Course::new(route, 3);
                let mut round = running(3, 0);
                round.event = e as u16;
                if let Game::Race(settings) = &mut round.game {
                    settings.route = r as u8;
                }
                let started = std::time::Instant::now();
                let view = view(&round, &events, Some(&course));
                let took = started.elapsed();
                let bytes = encode(&view).len();
                let MapMark::Line { points, .. } = &view.marks[0] else {
                    panic!("{:?}", view.marks);
                };
                println!(
                    "{}: {} points ({} on the map), {} barriers, view {bytes} B, built in {took:?}",
                    route.name,
                    route.line.len(),
                    points.len(),
                    route.barriers.len(),
                );
                let barriers = (view.objects.iter())
                    .filter(|o| matches!(o.kind, ObjectKind::Barrier { .. }))
                    .count();
                assert_eq!(barriers, route.barriers.len());
                assert_eq!(view.marks.len(), route.barriers.len() + 2);
                for &p in &route.line {
                    let off = (points.windows(2))
                        .map(|pair| crate::road_graph::segment_distance(p, pair[0], pair[1]))
                        .fold(f32::INFINITY, f32::min);
                    assert!(off <= MAP_TOLERANCE + 0.01, "{p} {off} m off");
                }
                assert!(bytes < 10000, "{}: {bytes} B", route.name);
            }
        }
    }
}
