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
//! (for the session), per route and traffic.

use std::cmp::Ordering;

use bevy::prelude::*;

use crate::net::protocol::PlayerId;
use crate::net::wire::{fields, tagged};
use crate::physics::collision::{Obstacles, Upright};
use crate::terrain::Terrain;

/// The most racers in a round (and grid spots on a route).
pub const MAX_RACERS: usize = 16;
/// The countdown before the green light (s).
pub const COUNTDOWN: f64 = 5.0;
/// Once the first racer is through, the others have this long (s).
pub const FINISH_GRACE: f64 = 60.0;
/// What the laps can be set to.
pub const LAPS: (u8, u8) = (1, 20);
/// A gate reaches this far past the road's edge on either side (m): running wide counts.
const GATE_REACH: f32 = 6.0;
/// A route's lap (a sprint's whole way) must be this long at least (m).
pub const SHORTEST: f32 = 500.0;
/// A car moving further than this between two of its states didn't drive through a gate
/// (it was put somewhere: m).
const JUMP: f32 = 60.0;
/// The most barriers a route has (more aren't taken from the wire).
pub const MAX_BARRIERS: usize = 4096;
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
        Vec2::new(h.sin(), -h.cos())
    }

    /// The yaw a car standing on it has.
    pub fn yaw(&self) -> f32 {
        yaw(self.forward())
    }

    /// The heading (compass degrees, 0..360) of a direction in the map frame.
    pub fn heading_of(forward: Vec2) -> f32 {
        forward.x.atan2(-forward.y).to_degrees().rem_euclid(360.0)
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

/// A barrier across a road a route doesn't take: where it stands on the road, the way
/// along the road away from the route (a unit vector), and its width (the road's and a
/// little more; m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barrier {
    pub at: Vec2,
    pub out: Vec2,
    pub width: f32,
}

/// A barrier's top above the road, and its depth along the road (its feet; m): what's
/// drawn and what cars hit.
pub const BARRIER_HEIGHT: f32 = 1.1;
pub const BARRIER_DEPTH: f32 = 0.6;

/// A route's barriers as obstacles for its racers' cars (`sim::step_car_among`): each a
/// box across its road, from under the ground to `BARRIER_HEIGHT` above it.
pub fn barrier_obstacles(barriers: &[Barrier], terrain: &Terrain) -> Obstacles {
    let ground = |p: Vec2| terrain.ground(p.x, p.y, f32::INFINITY).height;
    let boxes = (barriers.iter())
        .map(|barrier| {
            let across = barrier.out.perp();
            let side = across * barrier.width / 2.0;
            let heights = [barrier.at, barrier.at + side, barrier.at - side].map(ground);
            let low = heights.iter().copied().fold(f32::INFINITY, f32::min);
            let high = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            Upright {
                center: barrier.at,
                half: Vec2::new(barrier.width / 2.0, BARRIER_DEPTH / 2.0),
                bottom: low - 0.5,
                top: high + BARRIER_HEIGHT,
                angle: across.to_angle(),
            }
        })
        .collect();
    Obstacles::new(boxes, BARRIER_CELL)
}

/// The grid cell of a route's barriers as obstacles (m).
const BARRIER_CELL: f32 = 16.0;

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
    (-forward.x).atan2(-forward.y)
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
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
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
    /// The players' cars (races only: a time trial is driven in one's own).
    pub cars: Cars,
    /// The AI drivers on the grid after the players (races only), and how good they are
    /// (an index into `DIFFICULTIES`).
    pub ai: Vec<AiDriver>,
    pub ai_skill: u8,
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
            ai: Vec::new(),
            ai_skill: 1,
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
        self.ai.truncate(most);
        if !self.ai.is_empty() {
            self.traffic = false;
        }
        known_trims(&mut self.ai, &mut self.cars, trims, start);
    }

    /// The trim a new AI driver drives: the players' if they're lent one, else `start`
    /// (the start car's).
    pub fn new_ai_trim(&self, start: u16) -> u16 {
        match self.cars {
            Cars::Trim(trim) => trim,
            Cars::Own => start,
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

/// A time as minutes, seconds and tenths.
pub fn clock(seconds: f32) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u32;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// A best time on the server's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Best {
    pub name: String,
    /// A loop's lap, a sprint's whole way (s).
    pub time: f32,
}

fields!(GridSpot { at, heading });

fields!(Barrier { at, out, width });

fields!(Route {
    name,
    looped,
    grid,
    checkpoints,
    line,
    widths,
    marks,
    barriers,
    placed,
    open,
} check |route| {
    let n = route.line.len();
    let marks_fit = (route.marks.iter()).all(|&m| usize::from(m) < n)
        && route.marks.windows(2).all(|w| w[0] <= w[1]);
    route.widths.len() == n
        && (n == 0 || n >= 2)
        && marks_fit
        && route.grid.len() <= MAX_RACERS
        && route.barriers.len() <= MAX_BARRIERS
        && route.placed.len() <= MAX_BARRIERS
        && route.open.len() <= MAX_BARRIERS
});

fields!(Settings {
    route,
    laps,
    traffic,
    collisions,
    resets,
    cars,
    ai,
    ai_skill,
} check |settings| settings.ai.len() < MAX_RACERS);

tagged!(Cars {
    0 => Own,
    1 => Trim(trim),
});

fields!(AiDriver { trim });

fields!(Racer {
    player,
    name,
    gates,
    at,
    laps,
    finished,
    left,
    ai
});

fields!(Standing { racers, closes });

fields!(Entry {
    name,
    time,
    best_lap,
    left,
    ai
});

fields!(Results { route, entries });

fields!(Best { name, time });

/// What a player in a race or time trial is shown (the server's: see `views`), a part
/// each; each builder's own helpers go beside it, its imports inside it.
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
            let kept = crate::events::routes::simplify(&route.line, MAP_TOLERANCE, &[]);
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
            bots: &[],
            names: &HashMap::new(),
            cars: &HashMap::new(),
            catalogue: &catalogue,
        })
    }

    fn square_event() -> Vec<Event> {
        vec![Event {
            kind: EventKind::Race,
            name: "Square".into(),
            at: Vec2::ZERO,
            routes: vec![tests::square()],
            start: None,
            strip: None,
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
                        .map(|pair| {
                            let (a, b) = (pair[0], pair[1]);
                            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6))
                                .clamp(0.0, 1.0);
                            a.lerp(b, t).distance(p)
                        })
                        .fold(f32::INFINITY, f32::min);
                    assert!(off <= MAP_TOLERANCE + 0.01, "{p} {off} m off");
                }
                assert!(bytes < 6000, "{}: {bytes} B", route.name);
            }
        }
    }
}
