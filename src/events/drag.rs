//! The drag race's rules: the strip (a start line on a road and the road on from it), the
//! lobby's settings, the Christmas tree, the timing of a run and its timeslip (the round
//! itself, who's in and how it stands, is `round`'s).
//!
//! A round starts as a lobby at the event's marker, for two at most: alone, the host can
//! run solo or against one AI driver; a second player takes the AI's place. Running, it's
//! in a realm of its own without traffic: the cars are put staged in their lanes (the
//! front axle `ROLLOUT` before the start beam), held only while they settle (`SETTLE`);
//! after that nothing but the driver holds a car, so leaving early is a real jump start.
//! A sportsman tree: three ambers `AMBER` apart, the green `AMBER` after the last. The
//! server times each car at its simulation steps (`Clock`): the reaction is from the green
//! to leaving the start beam (negative: a red light), the elapsed times from leaving it.
//! A red light loses (both: whoever left first); otherwise the first over the line wins.

use bevy::prelude::*;

use super::race::{AiDriver, Cars, DIFFICULTIES, known_trims};
use crate::car::Car;
use crate::net::protocol::PlayerId;
use crate::net::wire::{Reader, fields, tagged};
use crate::sim::STEP;
use crate::terrain::Terrain;

/// A quarter mile (m), and the timeslip's marks along it (m): 60 ft, 330 ft, 1/8 mile,
/// 1000 ft, 1/4 mile.
pub const QUARTER: f32 = 402.336;
pub const MARKS: [f32; 5] = [18.288, 100.584, 201.168, 304.8, QUARTER];
pub const MARK_NAMES: [&str; 5] = ["60 ft", "330 ft", "1/8 mile", "1000 ft", "1/4 mile"];
/// Which of `MARKS` have a speed on the slip: the 1/8 mile and the finish.
pub const SPEED_MARKS: [usize; 2] = [2, 4];
const FINISH: usize = 4;
/// Staged, a car's front axle is this far before the start beam (m): the clock starts
/// when it has rolled that far.
pub const ROLLOUT: f32 = 0.3;
/// The road past the finish a strip has (m), and the least it needs.
pub const SHUTDOWN: f32 = 350.0;
const SHUTDOWN_LEAST: f32 = 300.0;
/// A strip's road is at least this wide (m), its start at most this far from the point
/// given (m), and its timed part turns at most this far from the way it starts (degrees).
const NARROWEST: f32 = 5.5;
const START_OFF: f32 = 5.0;
const BEND: f32 = 3.0;
/// Put on the line, the cars are held this long to settle (s).
pub const SETTLE: f64 = 1.0;
/// The tree: the first amber comes `STAGING` after the start plus up to `STAGING_SPREAD`
/// (s; hashed from the start, so it can't be counted in), the ambers `AMBER` apart, the
/// green `AMBER` after the third.
const STAGING: f64 = 3.0;
const STAGING_SPREAD: f64 = 1.5;
pub const AMBER: f64 = 0.5;
pub const AMBERS: usize = 3;
/// The run is over this long after the last car crossed the line (s: braking in the
/// shutdown zone), this long after the first if the other hasn't (s), and at the latest
/// this long after the green (s).
pub const SHUTDOWN_TIME: f64 = 8.0;
pub const FINISH_GRACE: f64 = 20.0;
pub const LONGEST: f64 = 60.0;
/// At most two race, a lane each.
pub const LANES: usize = 2;

/// When the tree turns green in a round started at `start` (both the server's clock, s).
pub fn green(start: f64) -> f64 {
    let hash = start.to_bits().wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
    let spread = hash as f64 / (1u64 << 24) as f64;
    start + STAGING + STAGING_SPREAD * spread + AMBER * AMBERS as f64
}

/// What the tree shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tree {
    /// Staged: the small lamps at the top are lit, and one of the three ambers (which, top
    /// down) once they count down: each goes out as the next comes on.
    Staged {
        amber: Option<u8>,
    },
    Green,
}

impl Tree {
    /// What it shows `t` seconds after the green (negative: before).
    pub fn at(t: f64) -> Self {
        if t >= 0.0 {
            return Self::Green;
        }
        let before = (-t / AMBER).ceil() as usize;
        Self::Staged {
            amber: (before <= AMBERS).then(|| (AMBERS - before) as u8),
        }
    }
}

/// A drag strip: the road from the start line on, through the finish and the shutdown
/// zone.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// The road's middle from the start line (its first point) on, map x and z.
    pub line: Vec<Vec2>,
    /// The road's width along the timed part (m, its narrowest).
    pub width: f32,
}

impl Strip {
    /// The strip starting at `at` (map x, z) down the road that way (`heading`, compass
    /// degrees), or what's wrong with it.
    pub fn resolve(terrain: &Terrain, at: Vec2, heading: f32) -> Result<Self, String> {
        let h = heading.to_radians();
        let forward = Vec2::new(h.sin(), -h.cos());
        let way = terrain.road_from(at, forward, QUARTER + SHUTDOWN);
        let Some(&(start, _)) = way.first() else {
            return Err("no road for its strip".into());
        };
        if start.distance(at) > START_OFF {
            return Err(format!(
                "its strip starts {:.0} m from the nearest road",
                start.distance(at)
            ));
        }
        let points: Vec<Vec2> = way.iter().map(|&(p, _)| p).collect();
        let mut along = vec![0.0];
        for pair in points.windows(2) {
            along.push(along[along.len() - 1] + pair[0].distance(pair[1]));
        }
        let length = along[along.len() - 1];
        if length < QUARTER + SHUTDOWN_LEAST {
            return Err(format!(
                "the road ends {length:.0} m from its strip's start: it needs {:.0} m",
                QUARTER + SHUTDOWN_LEAST
            ));
        }
        let timed = along.iter().take_while(|&&s| s <= QUARTER).count();
        let width = (way[..timed].iter().map(|&(_, w)| w)).fold(f32::INFINITY, f32::min);
        if width < NARROWEST {
            return Err(format!(
                "its strip is {width:.1} m wide at the narrowest: two lanes need {NARROWEST} m"
            ));
        }
        // Straight: every 20 m of the timed part runs within `BEND` of the first.
        let way_at = |i: usize| {
            let j = (i + 20).min(timed - 1);
            (points[j] - points[i]).normalize_or(forward)
        };
        let first = way_at(0);
        for i in (0..timed.saturating_sub(20)).step_by(10) {
            let turned = first.angle_to(way_at(i)).to_degrees().abs();
            if turned > BEND {
                return Err(format!(
                    "its strip turns {turned:.0}° {:.0} m from the start: the timed part has to \
                     be straight (within {BEND}°)",
                    along[i]
                ));
            }
        }
        let kept = simplify(&points, 0.1);
        Ok(Self {
            line: kept.into_iter().map(|i| points[i]).collect(),
            width,
        })
    }

    /// How long it is (m).
    pub fn length(&self) -> f32 {
        self.line.windows(2).map(|p| p[0].distance(p[1])).sum()
    }

    /// The point `s` metres from the start line along its middle (before the line and
    /// past its end: straight on), and the way it runs there.
    pub fn point(&self, s: f32) -> (Vec2, Vec2) {
        let mut left = s;
        let last = self.line.len().saturating_sub(2);
        for (i, pair) in self.line.windows(2).enumerate() {
            let length = pair[0].distance(pair[1]);
            if left <= length || i == last {
                let way = (pair[1] - pair[0]).normalize_or(Vec2::NEG_Y);
                return (pair[0] + way * left, way);
            }
            left -= length;
        }
        (self.line.first().copied().unwrap_or_default(), Vec2::NEG_Y)
    }

    /// Where `p` is along it: metres from the start line (negative before it) and metres
    /// right of its middle.
    pub fn along(&self, p: Vec2) -> (f32, f32) {
        let mut best = (f32::INFINITY, 0.0, 0.0);
        let mut from = 0.0;
        let last = self.line.len().saturating_sub(2);
        for (i, pair) in self.line.windows(2).enumerate() {
            let length = pair[0].distance(pair[1]);
            let way = (pair[1] - pair[0]).normalize_or(Vec2::NEG_Y);
            let t = (p - pair[0]).dot(way);
            // (The ends run straight on.)
            let least = if i == 0 { f32::NEG_INFINITY } else { 0.0 };
            let most = if i == last { f32::INFINITY } else { length };
            let t = t.clamp(least, most);
            let off = p - (pair[0] + way * t);
            if off.length() < best.0 {
                let right = Vec2::new(-way.y, way.x);
                best = (off.length(), from + t, off.dot(right));
            }
            from += length;
        }
        (best.1, best.2)
    }

    /// How far right of the road's middle `lane`'s middle is (m): lane 0 is the left one.
    pub fn lane_offset(&self, lane: usize) -> f32 {
        let side = if lane == 0 { -1.0 } else { 1.0 };
        side * self.width / 4.0
    }

    /// Where a car's middle is, staged in `lane` (map x, z), and its yaw: its front axle
    /// (`front_z` before its middle, a `CarSetup`'s) `ROLLOUT` before the start beam.
    pub fn stage(&self, lane: usize, front_z: f32) -> (Vec2, f32) {
        let (start, way) = self.point(0.0);
        let right = Vec2::new(-way.y, way.x);
        let at = start + right * self.lane_offset(lane) + way * (front_z - ROLLOUT);
        (at, (-way.x).atan2(-way.y))
    }

    /// Where `car`'s front axle is along the strip (m from the start beam).
    pub fn front(&self, car: &Car) -> f32 {
        let forward = (car.body.rotation * Vec3::NEG_Z).xz();
        self.along(car.body.position.xz() - forward * car.setup.front_z)
            .0
    }
}

/// The points of `line` to keep so none left out is more than `tolerance` off (m).
fn simplify(line: &[Vec2], tolerance: f32) -> Vec<usize> {
    let mut keep = vec![0];
    let mut from = 0;
    for to in 2..line.len() {
        let (a, b) = (line[from], line[to]);
        let way = (b - a).normalize_or_zero();
        let off = (from + 1..to).any(|i| (line[i] - a).perp_dot(way).abs() > tolerance);
        if off {
            keep.push(to - 1);
            from = to - 1;
        }
    }
    if line.len() > 1 {
        keep.push(line.len() - 1);
    }
    keep
}

/// What the host sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The players' cars: their own, or one trim lent to both.
    pub cars: Cars,
    /// The AI opponent, while the host is alone (and wants one), and how good it is (an
    /// index into `DIFFICULTIES`).
    pub ai: Option<AiDriver>,
    pub ai_skill: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cars: Cars::Own,
            ai: None,
            ai_skill: 1,
        }
    }
}

impl Settings {
    /// Within what can be set: the catalogue has `trims` trims (`start` the start car's,
    /// taken for one it hasn't), and an AI opponent only if `ai_allowed` (the host alone,
    /// the server taking one).
    pub fn clamped(mut self, trims: usize, start: u16, ai_allowed: bool) -> Self {
        self.ai_skill = self.ai_skill.min(DIFFICULTIES.len() as u8 - 1);
        if !ai_allowed {
            self.ai = None;
        }
        known_trims(&mut self.ai, &mut self.cars, trims, start);
        self
    }
}

/// A car's timeslip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slip {
    /// From the green to leaving the start beam (s): negative is a red light. None until
    /// it left.
    pub reaction: Option<f32>,
    /// The elapsed time at each of `MARKS` (s, from leaving the start beam).
    pub marks: [Option<f32>; 5],
    /// The speed at each of `SPEED_MARKS` (m/s).
    pub speeds: [Option<f32>; 2],
}

impl Slip {
    /// Left before the green.
    pub fn red_light(&self) -> bool {
        self.reaction.is_some_and(|reaction| reaction < 0.0)
    }

    /// The quarter mile's elapsed time (s), once over the line.
    pub fn elapsed(&self) -> Option<f32> {
        self.marks[FINISH]
    }

    /// From the green to the finish line (s): what the first over the line has least of.
    pub fn total(&self) -> Option<f32> {
        Some(self.reaction? + self.elapsed()?)
    }
}

/// Times a car down the strip, a simulation step at a time (the server's).
#[derive(Clone, Debug)]
pub struct Clock {
    /// When the tree turns green (s, the clock the steps' ends are given on).
    green: f64,
    /// Where the front axle was after the step before (m along the strip).
    last: Option<f32>,
    /// When it left the start beam (s).
    left: Option<f64>,
    pub slip: Slip,
}

impl Clock {
    pub fn new(green: f64) -> Self {
        Self {
            green,
            last: None,
            left: None,
            slip: Slip::default(),
        }
    }

    /// A simulation step ending at `end` (s) left the car's front axle `front` metres
    /// along the strip, the car going `speed` (m/s): the beams it crossed in the step are
    /// timed where between its ends they were crossed. Says whether the slip changed.
    pub fn step(&mut self, front: f32, speed: f32, end: f64) -> bool {
        let Some(last) = self.last.replace(front) else {
            return false;
        };
        // When in the step it was `at` metres along, if it got there in it.
        let crossed = |at: f32| {
            (last < at && front >= at).then(|| {
                let share = f64::from((at - last) / (front - last));
                end - f64::from(STEP) * (1.0 - share)
            })
        };
        let mut changed = false;
        if self.left.is_none()
            && let Some(left) = crossed(0.0)
        {
            self.left = Some(left);
            self.slip.reaction = Some((left - self.green) as f32);
            changed = true;
        }
        let Some(left) = self.left else {
            return changed;
        };
        for (i, &mark) in MARKS.iter().enumerate() {
            if self.slip.marks[i].is_none()
                && let Some(at) = crossed(mark)
            {
                self.slip.marks[i] = Some((at - left) as f32);
                if let Some(j) = SPEED_MARKS.iter().position(|&m| m == i) {
                    self.slip.speeds[j] = Some(speed);
                }
                changed = true;
            }
        }
        changed
    }
}

/// A car timed down a strip on the server: its clock, stepped with the car.
pub struct Timed {
    strip: std::sync::Arc<Strip>,
    pub clock: Clock,
}

impl Timed {
    /// A car on `strip` whose tree turns green at `green` (s, the server's clock).
    pub fn new(strip: std::sync::Arc<Strip>, green: f64) -> Self {
        Self {
            strip,
            clock: Clock::new(green),
        }
    }

    /// A simulation step ending at `end` (s, the server's clock) left `car` where it is.
    pub fn step(&mut self, car: &Car, end: f64) {
        let front = self.strip.front(car);
        self.clock.step(front, car.forward_speed(), end);
    }
}

/// A lane of a run: who's in it and their slip so far.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub player: PlayerId,
    pub name: String,
    pub ai: bool,
    /// Left the round before it was over.
    pub left: bool,
    pub slip: Slip,
}

/// How a run under way stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// When the tree turns green (s, the server's clock).
    pub green: f64,
    /// The lanes, left first: one (a solo run) or two.
    pub lanes: Vec<Lane>,
    /// When it's over at the latest (s, the server's clock).
    pub closes: f64,
}

/// Why a run's winner won.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A run alone: nobody to beat.
    Solo,
    /// First over the line.
    First,
    /// The other left before the green.
    RedLight,
    /// Both left before the green: the other left first.
    BothRed,
    /// The other didn't finish (or left the round).
    Alone,
    /// Nobody finished.
    Nobody,
}

/// Who won `lanes` (their place), and why.
pub fn judge(lanes: &[Lane]) -> (Option<u8>, Verdict) {
    let [a, b] = lanes else {
        return (None, Verdict::Solo);
    };
    let other = |lane: usize| Some(1 - lane as u8);
    match (a.slip.red_light(), b.slip.red_light()) {
        (true, true) => {
            // The first to leave: the more negative reaction (the same green for both).
            let first = if a.slip.reaction <= b.slip.reaction {
                0
            } else {
                1
            };
            (other(first), Verdict::BothRed)
        }
        (true, false) => (Some(1), Verdict::RedLight),
        (false, true) => (Some(0), Verdict::RedLight),
        (false, false) => {
            let total = |lane: &Lane| lane.slip.total().filter(|_| !lane.left);
            match (total(a), total(b)) {
                (Some(x), Some(y)) => (Some(if x <= y { 0 } else { 1 }), Verdict::First),
                (Some(_), None) => (Some(0), Verdict::Alone),
                (None, Some(_)) => (Some(1), Verdict::Alone),
                (None, None) => (None, Verdict::Nobody),
            }
        }
    }
}

/// How a run ended: every lane's slip, who won (their lane) and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeslip {
    pub lanes: Vec<Lane>,
    pub winner: Option<u8>,
    pub verdict: Verdict,
}

impl Timeslip {
    pub fn of(run: &Run) -> Self {
        let (winner, verdict) = judge(&run.lanes);
        Self {
            lanes: run.lanes.clone(),
            winner,
            verdict,
        }
    }

    /// For people, in a line.
    pub fn text(&self) -> String {
        let name = |lane: &Lane| super::racing::marked(&lane.name, lane.ai);
        let winner = (self.winner).and_then(|lane| self.lanes.get(usize::from(lane)));
        let loser = (self.winner).and_then(|lane| self.lanes.get(1 - usize::from(lane)));
        let et = |lane: &Lane| match lane.slip.elapsed() {
            Some(time) => format!("{time:.3} s"),
            None => "no time".into(),
        };
        match (self.verdict, winner, loser) {
            (Verdict::Solo, ..) => match self.lanes.first() {
                Some(lane) if lane.slip.red_light() => {
                    format!("{}: red light ({})", name(lane), et(lane))
                }
                Some(lane) => format!("{}: {}", name(lane), et(lane)),
                None => String::new(),
            },
            (Verdict::First, Some(winner), Some(loser)) => {
                let gap = (loser.slip.total()).zip(winner.slip.total());
                let gap = gap.map_or(0.0, |(l, w)| l - w);
                format!(
                    "{} wins by {gap:.3} s ({} against {})",
                    name(winner),
                    et(winner),
                    et(loser)
                )
            }
            (Verdict::RedLight, Some(winner), Some(loser)) => {
                format!(
                    "{} wins: {} left before the green",
                    name(winner),
                    name(loser)
                )
            }
            (Verdict::BothRed, Some(winner), Some(loser)) => format!(
                "{} wins: both left before the green, {} first",
                name(winner),
                name(loser)
            ),
            (Verdict::Alone, Some(winner), Some(loser)) => {
                format!("{} wins: {} didn't finish", name(winner), name(loser))
            }
            _ => "Nobody finished".into(),
        }
    }
}

// (A line to walk, a width to halve: whatever a server sends.)
fields!(Strip { line, width } check |strip| strip.line.len() >= 2
    && strip.line.windows(2).all(|p| p[0].distance(p[1]) > 1e-3)
    && (1.0..100.0).contains(&strip.width));

fields!(Settings { cars, ai, ai_skill });

fields!(Slip {
    reaction,
    marks,
    speeds
});

fields!(Lane {
    player,
    name,
    ai,
    left,
    slip
});

/// The lanes of a run or a slip, as read: two at most.
fn get_lanes(r: &mut Reader) -> Option<Vec<Lane>> {
    let lanes: Vec<Lane> = r.get()?;
    (lanes.len() <= LANES).then_some(lanes)
}

fields!(Run {
    green,
    lanes: get_lanes,
    closes
});

tagged!(Verdict {
    0 => Solo,
    1 => First,
    2 => RedLight,
    3 => BothRed,
    4 => Alone,
    5 => Nobody,
});

fields!(Timeslip {
    lanes: get_lanes,
    winner,
    verdict,
} check |slip| (slip.winner)
    .is_none_or(|lane| usize::from(lane) < slip.lanes.len() && slip.lanes.len() == 2));

/// What a player in a drag race is shown (the server's: see `views`), a part each; each
/// builder's own helpers go beside it, its imports inside it.
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod shown {
    use crate::events::round::{Action, Round};
    use crate::events::view::*;
    use crate::events::views::Viewer;
    use crate::net::protocol::PlayerId;

    // The menus: the window, the central menu's rows, and acts on them.

    /// The lobby's id, rows and helpers.
    pub mod menus {
        use crate::events::drag::{Lane, MARK_NAMES, SPEED_MARKS, Timeslip};
        use crate::events::race::shown::menus::marked;
        use crate::events::view::{Rgba, Row, RowKind};

        pub const LOBBY: u16 = 1;
        pub const WIDTH: f32 = 460.0;

        /// The rows' ids (each player's is `race`'s `player_row`).
        pub mod rows {
            pub const WAITING: u16 = 2;
            pub const START: u16 = 3;
            pub const ABOUT: u16 = 4;
            pub const SLIP: u16 = 20;
            pub const SLIP_TABLE: u16 = 21;
            pub const RACERS: u16 = 30;
            pub const OTHER_LANE: u16 = 31;
            pub const AI: u16 = 40;
            pub const NOT_WITH_TWO: u16 = 41;
            pub const RACE_AI: u16 = 42;
            pub const NO_AI: u16 = 43;
            pub const DIFFICULTY: u16 = 44;
            pub const ITS_CAR: u16 = 45;
            pub const AI_NOTE: u16 = 46;
            pub const CARS: u16 = 47;
            pub const PLAYERS_DRIVE: u16 = 48;
            pub const LENT: u16 = 49;
            pub const WHO_SETS: u16 = 50;
        }

        /// The slip's colours: what a row is, a value, a red light, the winner's.
        const NAMES: Rgba = Rgba::rgb(170, 170, 170);
        const VALUE: Rgba = Rgba::rgb(235, 235, 235);
        const RED: Rgba = Rgba::rgb(255, 90, 70);
        const WON: Rgba = Rgba::rgb(255, 210, 40);

        /// A time on the slip.
        fn seconds(time: Option<f32>) -> String {
            time.map_or_else(|| "–".into(), |time| format!("{time:.3}"))
        }

        /// A speed on the slip (given in m/s).
        fn kmh(speed: Option<f32>) -> String {
            speed.map_or_else(|| "–".into(), |speed| format!("{:.1}", speed * 3.6))
        }

        /// The slip's rows: what each is called, and each lane's value (the winner's
        /// lane `winner`).
        pub fn slip_rows(lanes: &[Lane], winner: Option<u8>) -> Vec<(String, Vec<String>)> {
            let each =
                |value: &dyn Fn(&Lane) -> String| lanes.iter().map(value).collect::<Vec<_>>();
            let mut rows = vec![
                (String::new(), each(&|lane| marked(&lane.name, lane.ai))),
                (
                    "Reaction".into(),
                    each(&|lane| match lane.slip.reaction {
                        Some(reaction) if reaction < 0.0 => format!("{reaction:.3} red light"),
                        reaction => seconds(reaction),
                    }),
                ),
            ];
            for (i, name) in MARK_NAMES.into_iter().enumerate() {
                rows.push((name.into(), each(&|lane| seconds(lane.slip.marks[i]))));
                if let Some(j) = SPEED_MARKS.iter().position(|&mark| mark == i) {
                    rows.push(("km/h".into(), each(&|lane| kmh(lane.slip.speeds[j]))));
                }
            }
            if lanes.len() > 1 {
                let result = |lane: usize| match winner {
                    Some(winner) if usize::from(winner) == lane => "Win".to_string(),
                    Some(_) => "–".to_string(),
                    None => String::new(),
                };
                rows.push((String::new(), (0..lanes.len()).map(result).collect()));
            }
            rows
        }

        /// The last run's timeslip: its heading, and a table with a column for each lane.
        pub fn timeslip(slip: &Timeslip, list: &mut Vec<Row>) {
            let heading = format!("Timeslip: {}", slip.text());
            list.push(Row::section(rows::SLIP, heading));
            let cells = (slip_rows(&slip.lanes, slip.winner).into_iter())
                .map(|(name, values)| {
                    let values = values.into_iter().enumerate().map(|(lane, value)| {
                        let won = slip.winner.is_some_and(|w| usize::from(w) == lane);
                        let color = match () {
                            _ if value.ends_with("red light") => RED,
                            _ if value == "Win" || (won && value.is_empty()) => WON,
                            _ => VALUE,
                        };
                        (value, color)
                    });
                    std::iter::once((name, NAMES)).chain(values).collect()
                })
                .collect();
            list.push(Row::new(rows::SLIP_TABLE, RowKind::Table { cells }));
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            use crate::events::drag::{Slip, Verdict};

            fn lane(name: &str, reaction: Option<f32>, marks: [Option<f32>; 5]) -> Lane {
                Lane {
                    player: 0,
                    name: name.into(),
                    ai: name == "Rolf",
                    left: false,
                    slip: Slip {
                        reaction,
                        marks,
                        speeds: [marks[2].map(|_| 29.5), marks[4].map(|_| 36.4)],
                    },
                }
            }

            /// The slip's rows for a run won on the other's red light, and its table in the
            /// lobby: the red light red, the win gold.
            #[test]
            fn the_slip_says_how_it_went() {
                let marks = [
                    Some(2.615),
                    Some(7.223),
                    Some(11.046),
                    Some(14.356),
                    Some(17.171),
                ];
                let lanes = vec![
                    lane("Anna", Some(0.412), marks),
                    lane("Rolf", Some(-0.031), [Some(2.7), None, None, None, None]),
                ];
                let rows = slip_rows(&lanes, Some(0));
                let row = |name: &str| {
                    let row = rows.iter().find(|row| row.0 == name).unwrap();
                    row.1.join(" | ")
                };
                assert_eq!(rows[0].1, ["Anna", "Rolf (AI)"]);
                assert_eq!(row("Reaction"), "0.412 | -0.031 red light");
                assert_eq!(row("60 ft"), "2.615 | 2.700");
                assert_eq!(row("1/4 mile"), "17.171 | –");
                assert_eq!(rows.last().unwrap().1, ["Win", "–"]);
                assert_eq!(rows.iter().filter(|row| row.0 == "km/h").count(), 2);
                assert_eq!(rows[rows.len() - 2].1, ["131.0", "–"]);
                let slip = Timeslip {
                    lanes,
                    winner: Some(0),
                    verdict: Verdict::RedLight,
                };
                let mut list = Vec::new();
                timeslip(&slip, &mut list);
                let RowKind::Table { cells } = &list[1].kind else {
                    panic!("a table");
                };
                assert_eq!(cells.len(), rows.len());
                assert_eq!(cells[1][0], ("Reaction".to_string(), NAMES));
                assert_eq!(cells[1][2], ("-0.031 red light".to_string(), RED));
                assert_eq!(cells.last().unwrap()[1], ("Win".to_string(), WON));
            }
        }
    }

    /// The window: the lobby (with the last run's timeslip), the host's to set.
    pub fn menu(viewer: &Viewer) -> Option<Menu> {
        use crate::events::race::shown::menus::{self as race, called, marked};
        use crate::events::round::{Outcome, Phase};
        use menus::rows;
        let round = viewer.round;
        let Phase::Lobby { last } = &round.phase else {
            return None;
        };
        let settings = round.game.drag()?;
        let event = viewer.event()?;
        let catalogue = viewer.catalogue;
        let host = viewer.hosting();
        let two = round.players.len() > 1;
        let mut list = Vec::new();
        if !host {
            let text = format!(
                "Waiting for {} to start the race.",
                called(viewer, round.host)
            );
            list.push(Row::note(rows::WAITING, text));
        } else if round.preparing {
            list.push(Row::note(rows::WAITING, "Preparing the cars…"));
        } else if settings.ai.is_some() && round.ai_room == 0 {
            list.push(Row::warning(
                rows::WAITING,
                "Races have all the server's AI drivers now: run without one, or wait for a \
                 race to end.",
            ));
        } else {
            let start = match (two, settings.ai.is_some()) {
                (true, _) => "Start the race",
                (false, true) => "Race the AI opponent",
                (false, false) => "Run alone",
            };
            list.push(Row::button(rows::START, start));
        }
        list.push(Row::button(LEAVE, "Leave"));
        if let Some(Outcome::Drag(slip)) = last {
            menus::timeslip(slip, &mut list);
        }
        list.push(Row::note(
            rows::ABOUT,
            "A quarter mile from a standing start, a lane each. On the line nothing holds \
             your car but you: wait for the green. Leaving before it is a red light, and \
             loses.",
        ));
        list.push(Row::section(rows::RACERS, "Racers"));
        for (lane, &player) in round.players.iter().enumerate() {
            let side = if lane == 0 { "left lane" } else { "right lane" };
            let id = race::player_row(player);
            list.push(if player == round.host || !host {
                Row::info(id, called(viewer, player), side)
            } else {
                let label = format!("{}: let them set it", called(viewer, player));
                Row::button_with(id, label, side)
            });
        }
        if !two {
            list.push(match settings.ai {
                Some(_) => {
                    let name = marked(&crate::events::ai::name(0), true);
                    Row::info(rows::OTHER_LANE, name, "right lane")
                }
                None => Row::note(
                    rows::OTHER_LANE,
                    "Anyone stopping on the marker joins, in the right lane.",
                ),
            });
        }
        // The AI opponent and the cars: the host's.
        let mut more = vec![Row::section(rows::AI, "AI opponent")];
        if two {
            more.push(Row::note(rows::NOT_WITH_TWO, "Not with two players."));
        } else {
            let on = settings.ai.is_some();
            let can = on || round.ai_room > 0;
            more.push(Row::toggle(rows::RACE_AI, "Race an AI driver", on).enabled(can));
            if !can {
                let text = "The server takes no more AI drivers now.";
                more.push(Row::note(rows::NO_AI, text));
            }
            if let Some(driver) = settings.ai {
                let level = usize::from(settings.ai_skill);
                let names = race::difficulties();
                more.push(Row::choice(rows::DIFFICULTY, "Difficulty", names, level));
                let (trims, trim) = (race::trims(catalogue), usize::from(driver.trim));
                more.push(Row::choice(rows::ITS_CAR, "Its car", trims, trim));
                more.push(Row::note(
                    rows::AI_NOTE,
                    "Stock, full and on fresh tires. A second player stopping on the marker \
                     takes its place.",
                ));
            }
        }
        more.push(Row::section(rows::CARS, "Cars"));
        let ids = (rows::PLAYERS_DRIVE, rows::LENT);
        race::players_cars(settings.cars, catalogue, ids, &mut more);
        list.extend(more.into_iter().map(|row| {
            let enabled = row.enabled && host;
            row.enabled(enabled)
        }));
        if !host {
            let text = format!("{} sets these.", called(viewer, round.host));
            list.push(Row::note(rows::WHO_SETS, text));
        }
        let title = format!("{} ({})", event.name, round.game.title());
        Some(Menu::new(menus::LOBBY, title, menus::WIDTH, list))
    }

    /// Rows for the central menu while it runs: what it is.
    pub fn central(viewer: &Viewer) -> Vec<Row> {
        let round = viewer.round;
        let title = Row::section(menus::rows::AI, round.game.title());
        if round.running() {
            vec![title]
        } else {
            Vec::new()
        }
    }

    /// What `player`'s act in the lobby asks: start, hand over setting the race, or the
    /// settings changed (the server checks it's the host's to do).
    pub fn act(
        round: &Round,
        _player: PlayerId,
        act: &MenuAct,
        catalogue: &crate::catalogue::Shared,
    ) -> Option<Action> {
        use crate::events::race::{AiDriver, Cars, shown::menus as race};
        use crate::events::round::Game;
        use menus::rows;
        if act.menu != menus::LOBBY {
            return None;
        }
        let mut settings = *round.game.drag()?;
        match (act.row, act.act) {
            (rows::START, Act::Press) => return Some(Action::Start),
            (rows::RACE_AI, Act::Toggle(on)) => {
                settings.ai = on.then(|| AiDriver {
                    trim: match settings.cars {
                        Cars::Trim(trim) => trim,
                        Cars::Own => crate::events::ai::start_trim(catalogue),
                    },
                });
            }
            (rows::DIFFICULTY, Act::Choose(i)) => settings.ai_skill = i as u8,
            (rows::ITS_CAR, Act::Choose(trim)) => settings.ai.as_mut()?.trim = trim,
            (rows::PLAYERS_DRIVE, Act::Choose(i)) => settings.cars = race::cars_chosen(i),
            (row, Act::Press) => {
                let other = (round.players.iter()).find(|&&p| race::player_row(p) == row)?;
                return Some(Action::Host(*other));
            }
            _ => return None,
        }
        Some(Action::Game(Game::Drag(settings)))
    }

    // The rules, the bar and the sounds.

    /// What the round changes about playing: while it runs, in a world of its own, held
    /// only while the cars settle on the line (nothing holds them at the tree).
    pub fn rules(viewer: &Viewer) -> Rules {
        let Some(start) = viewer.start() else {
            return Rules {
                leave: Some("Leave".into()),
                ..Rules::default()
            };
        };
        Rules {
            held_until: Some(Time::server(start + super::SETTLE)),
            ghost_players: false,
            private: true,
            leave: Some("Leave the drag race".into()),
        }
    }

    /// The bar's tree: its lamps' colours, their size and the staging lamp's (points).
    const BAR_AMBER: Rgba = Rgba::rgb(255, 170, 20);
    const BAR_GREEN: Rgba = Rgba::rgb(60, 255, 90);
    const BAR_RED: Rgba = Rgba::rgb(255, 50, 40);
    const BAR_LAMP: f32 = 18.0;
    const BAR_STAGE: f32 = 10.8;
    /// The bar's colours: "Go!", a red light's, a finish's.
    const GO_GREEN: Rgba = Rgba::rgb(80, 255, 80);
    const RED_TEXT: Rgba = Rgba::rgb(255, 80, 60);
    const GOLD: Rgba = Rgba::rgb(255, 210, 40);

    /// The bar's tree, lying on its side: a line per lane, its staging lamp, the three
    /// ambers, the green and the red, lit as the tree in the world (on our car's
    /// timeline).
    fn bar_tree(run: &super::Run, start: f64) -> Vec<HudLine> {
        use super::{AMBER, AMBERS};
        let green = run.green;
        let never = lamp(BAR_GREEN, green, Some(green));
        (run.lanes.iter())
            .map(|lane| {
                let red = (lane.slip.reaction)
                    .filter(|&reaction| reaction < 0.0)
                    .map(|reaction| green + f64::from(reaction));
                let stage = Lamp {
                    color: BAR_AMBER,
                    on: Time::server(start),
                    off: None,
                };
                let mut lamps: Vec<Lamp> = (0..AMBERS)
                    .map(|i| {
                        let on = green - AMBER * (AMBERS - i) as f64;
                        lamp(BAR_AMBER, on, Some(on + AMBER))
                    })
                    .collect();
                lamps.push(match red {
                    Some(_) => Lamp {
                        color: BAR_GREEN,
                        ..never
                    },
                    None => lamp(BAR_GREEN, green, None),
                });
                lamps.push(match red {
                    Some(left) => lamp(BAR_RED, left, None),
                    None => Lamp {
                        color: BAR_RED,
                        ..never
                    },
                });
                HudLine::new(vec![
                    Piece::new(PieceKind::Lamps(vec![stage]), Rgba::WHITE, BAR_STAGE),
                    Piece::new(PieceKind::Lamps(lamps), Rgba::WHITE, BAR_LAMP),
                ])
            })
            .collect()
    }

    /// The bar at the top while a run is on: the tree, what to do (staging, staged, go),
    /// then our reaction and times as they come, and who won once that's known; leaving.
    pub fn hud(viewer: &Viewer) -> Vec<HudLine> {
        use super::{MARK_NAMES, SETTLE, SPEED_MARKS, Verdict, judge};
        let (Some(start), Some(run)) = (viewer.start(), viewer.round.run()) else {
            return Vec::new();
        };
        let white = Rgba::WHITE;
        let mut lines = bar_tree(run, start);
        let lanes = &run.lanes;
        let ours = lanes.iter().position(|lane| lane.player == viewer.player);
        if let Some(me) = ours.map(|lane| &lanes[lane]) {
            let slip = &me.slip;
            let green = Time::our_car(run.green);
            match slip.reaction {
                None => {
                    let settled = Time::server(start + SETTLE);
                    let staged = "Staged: first gear, and go on the green";
                    lines.extend([
                        HudLine::text("Staging…", white, 18.0).until(settled),
                        (HudLine::text(staged, white, 18.0).from(settled)).until(green),
                        HudLine::text("Go!", GO_GREEN, 40.0).from(green),
                    ]);
                }
                Some(reaction) if reaction < 0.0 => {
                    let text = format!("Red light: {:.3} s early", -reaction);
                    lines.push(HudLine::text(text, RED_TEXT, 24.0));
                }
                Some(reaction) => {
                    let text = format!("Reaction {reaction:.3} s");
                    lines.push(HudLine::text(text, white, 18.0));
                }
            }
            // The latest mark passed; the clock until the finish.
            let done = slip.elapsed().is_some();
            if let Some(i) = slip.marks.iter().rposition(|mark| mark.is_some()) {
                let speed = (SPEED_MARKS.iter().position(|&mark| mark == i))
                    .and_then(|j| slip.speeds[j])
                    .map_or_else(String::new, |speed| format!(" at {:.0} km/h", speed * 3.6));
                let time = slip.marks[i].map_or_else(|| "–".into(), |t| format!("{t:.3}"));
                let text = format!("{} {time} s{speed}", MARK_NAMES[i]);
                let (color, size) = if done { (GOLD, 24.0) } else { (white, 18.0) };
                lines.push(HudLine::text(text, color, size));
            }
            if let (false, Some(reaction)) = (done, slip.reaction) {
                let left = Time::our_car(run.green + f64::from(reaction));
                lines.push(HudLine::new(vec![
                    Piece::timer(left, false, TimerFormat::SecondsTenths, white, 22.0),
                    Piece::text(" s", white, 22.0),
                ]));
            }
            // Who won, once it's decided: a red light, or everyone over the line.
            let decided = lanes.iter().any(|lane| lane.slip.red_light())
                || lanes.iter().all(|lane| lane.slip.elapsed().is_some());
            if let (true, (Some(winner), verdict)) = (lanes.len() > 1 && decided, judge(lanes)) {
                let won = Some(usize::from(winner)) == ours;
                let text = match (won, verdict) {
                    (true, Verdict::RedLight | Verdict::BothRed) => "You win: they left early",
                    (true, _) => "You win!",
                    (false, Verdict::RedLight | Verdict::BothRed) => "You lose: you left early",
                    (false, _) => "You lose",
                };
                lines.push(HudLine::text(text, GOLD, 24.0));
            }
        }
        let leave = Piece::button(LEAVE, "Leave the drag race");
        lines.push(HudLine::new(vec![leave]));
        lines
    }

    /// Sounds at their times: a beep for each amber, the trumpet's chord at the green
    /// (on our car's timeline, as the tree).
    pub fn cues(viewer: &Viewer) -> Vec<Cue> {
        use super::{AMBER, AMBERS};
        let Some(run) = viewer.round.run().filter(|_| viewer.round.running()) else {
            return Vec::new();
        };
        (0..=AMBERS)
            .map(|i| Cue {
                at: Time::our_car(run.green - AMBER * (AMBERS - i) as f64),
                sound: if i == AMBERS { Sound::Go } else { Sound::Count },
            })
            .collect()
    }

    // The world and the map.

    use crate::events::drag::{AMBER, AMBERS, MARKS, QUARTER, Strip};
    use bevy::math::Vec2;

    /// The paint on the road (sRGB), its lines' depths along the strip, the middle line's
    /// width, its dashes' length and how far apart they begin (m).
    const PAINT: Rgba = Rgba::rgb(237, 237, 234);
    const START_LINE: f32 = 0.3;
    const FINISH_LINE: f32 = 0.8;
    const EIGHTH_LINE: f32 = 0.15;
    const MIDDLE: f32 = 0.12;
    const DASH: (f32, f32) = (3.0, 9.0);
    /// The markings begin this far before the start line (m).
    const BEFORE: f32 = 12.0;
    /// The finish's banner (alpha too).
    const FINISH: Rgba = Rgba::rgb(255, 210, 40).with_alpha(230);
    /// The tree stands this far past the start line (m), between the lanes.
    const TREE_AHEAD: f32 = 12.0;
    /// Its lamps, top down: each one's height (m) and radius (m); the columns are this far
    /// either side of the post (m), the stage lamps' pairs this far either side of a
    /// column.
    const STAGE_LAMPS: [f32; 2] = [3.3, 3.08];
    const AMBER_LAMPS: [f32; AMBERS] = [2.76, 2.42, 2.08];
    const GREEN_LAMP: f32 = 1.74;
    const RED_LAMP: f32 = 1.4;
    const LAMP: f32 = 0.14;
    const SMALL_LAMP: f32 = 0.075;
    const COLUMN: f32 = 0.22;
    const STAGE_PAIR: f32 = 0.09;
    /// The lamps' colours.
    pub const AMBER_LIT: Rgba = Rgba::rgb(255, 158, 13);
    pub const GREEN_LIT: Rgba = Rgba::rgb(26, 255, 64);
    pub const RED_LIT: Rgba = Rgba::rgb(255, 20, 13);
    /// The strip on the map.
    const MAP_COLOR: Rgba = Rgba::rgb(205, 255, 50);
    const MAP_WIDTH: f32 = 5.0;
    /// The objects' ids.
    pub const START_ID: u16 = 0;
    pub const FINISH_LINE_ID: u16 = 1;
    pub const EIGHTH_ID: u16 = 2;
    pub const MIDDLE_ID: u16 = 3;
    pub const BANNER_ID: u16 = 4;
    pub const TREE_ID: u16 = 5;

    /// The strip's middle from `from` to `to` metres along it: its points between, and the
    /// ends.
    fn part(strip: &Strip, from: f32, to: f32) -> Vec<Vec2> {
        let mut points = vec![strip.point(from).0];
        let mut s = 0.0;
        for pair in strip.line.windows(2) {
            s += pair[0].distance(pair[1]);
            if s > from + 0.5 && s < to - 0.5 {
                points.push(pair[1]);
            }
        }
        points.push(strip.point(to).0);
        points
    }

    /// A line across the strip, `depth` deep, ending `s` metres along it.
    fn across(strip: &Strip, s: f32, depth: f32) -> ObjectKind {
        let (at, way) = strip.point(s - depth / 2.0);
        let right = Vec2::new(-way.y, way.x) * (strip.width / 2.0);
        ObjectKind::RoadLine {
            points: vec![at - right, at + right],
            width: depth,
            color: PAINT,
            dash: None,
        }
    }

    /// A lamp lit from `on` on our car's timeline (until `off`).
    fn lamp(color: Rgba, on: f64, off: Option<f64>) -> Lamp {
        let at = |at| Time {
            at,
            clock: Clock::OurCar,
        };
        Lamp {
            color,
            on: at(on),
            off: off.map(at),
        }
    }

    /// The tree's lamps: a column for each lane (the left one's on the left as the cars
    /// see it), lit as the run goes (a lane without a car stays dark).
    fn tree_lamps(viewer: &Viewer, start: f64) -> Vec<TreeLamp> {
        let Some(run) = viewer.round.run() else {
            return Vec::new();
        };
        let green = run.green;
        let mut lamps = Vec::new();
        for lane in 0..2 {
            let x = if lane == 0 { -COLUMN } else { COLUMN };
            let staged = run.lanes.get(lane);
            // When this lane's car left the start beam before the green, if it did.
            let red = staged
                .and_then(|lane| lane.slip.reaction)
                .filter(|&reaction| reaction < 0.0)
                .map(|reaction| green + f64::from(reaction));
            // Lit from `on` to `off` if the lane has a car, else never.
            let lit =
                |color, on: Option<f64>, off: Option<f64>| match on.filter(|_| staged.is_some()) {
                    Some(on) => lamp(color, on, off),
                    None => lamp(color, green, Some(green)),
                };
            let mut add = |right: f32, up: f32, radius: f32, lamp: Lamp| {
                lamps.push(TreeLamp {
                    right,
                    up,
                    radius,
                    lamp,
                })
            };
            for up in STAGE_LAMPS {
                for side in [-STAGE_PAIR, STAGE_PAIR] {
                    add(x + side, up, SMALL_LAMP, lit(AMBER_LIT, Some(start), None));
                }
            }
            for (i, up) in AMBER_LAMPS.into_iter().enumerate() {
                let on = green - AMBER * (AMBERS - i) as f64;
                add(x, up, LAMP, lit(AMBER_LIT, Some(on), Some(on + AMBER)));
            }
            let go = if red.is_some() { None } else { Some(green) };
            add(x, GREEN_LAMP, LAMP, lit(GREEN_LIT, go, None));
            add(x, RED_LAMP, LAMP, lit(RED_LIT, red, None));
        }
        lamps
    }

    /// Things in the world (the round's realm) while the run is on: the paint (the start
    /// line, the line at the 1/8 mile, the finish line, the dashes between the lanes), the
    /// finish's banner and the tree between the lanes past the start line.
    pub fn objects(viewer: &Viewer) -> Vec<Object> {
        let (Some(strip), crate::events::round::Phase::Running { start, .. }) =
            (viewer.strip, &viewer.round.phase)
        else {
            return Vec::new();
        };
        if viewer.round.run().is_none() {
            return Vec::new();
        }
        // The dashes: as many whole ones as begin `DASH.1` apart before the finish.
        let dashes = ((QUARTER + BEFORE - DASH.0) / DASH.1).floor();
        let last = -BEFORE + dashes * DASH.1 + DASH.0;
        let (finish, forward) = strip.point(QUARTER);
        let (tree, way) = strip.point(TREE_AHEAD);
        let object = |id, kind| Object { id, kind };
        vec![
            object(START_ID, across(strip, 0.0, START_LINE)),
            object(
                FINISH_LINE_ID,
                across(strip, QUARTER + FINISH_LINE, FINISH_LINE),
            ),
            object(
                EIGHTH_ID,
                across(strip, MARKS[2] + EIGHTH_LINE, EIGHTH_LINE),
            ),
            object(
                MIDDLE_ID,
                ObjectKind::RoadLine {
                    points: part(strip, -BEFORE, last),
                    width: MIDDLE,
                    color: PAINT,
                    dash: Some((DASH.0, DASH.1 - DASH.0)),
                },
            ),
            object(
                BANNER_ID,
                ObjectKind::Gate {
                    at: finish,
                    forward,
                    width: strip.width,
                    color: FINISH,
                },
            ),
            object(
                TREE_ID,
                ObjectKind::LampTree {
                    at: tree,
                    forward: -way,
                    lamps: tree_lamps(viewer, *start),
                },
            ),
        ]
    }

    /// Marks on the map: the strip, from the start line to the finish.
    pub fn marks(viewer: &Viewer) -> Vec<MapMark> {
        let strip = viewer.event().and_then(|event| event.strip.as_ref());
        let Some(strip) = strip.or(viewer.strip) else {
            return Vec::new();
        };
        vec![MapMark::Line {
            points: vec![strip.line[0], strip.point(QUARTER).0],
            color: MAP_COLOR,
            width: MAP_WIDTH,
        }]
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The repo's strip (as in `assets/events.cfg`: the road north out of Baunach).
    pub(crate) const LISTED: &str =
        "drag -222.8 2086.7 Drag Strip Baunach\n  strip -229.5 2062.5 350\n";

    /// It, found on the map (once for all the tests).
    pub(crate) fn strip() -> Strip {
        static STRIP: std::sync::LazyLock<Strip> = std::sync::LazyLock::new(|| {
            let terrain = Terrain::baked();
            let mut events = crate::events::parse(LISTED).unwrap();
            crate::events::resolve(&mut events, &terrain).unwrap();
            events[0].strip.clone().unwrap()
        });
        STRIP.clone()
    }

    fn lane(reaction: Option<f32>, elapsed: Option<f32>) -> Lane {
        let mut slip = Slip {
            reaction,
            ..default()
        };
        slip.marks[FINISH] = elapsed;
        Lane {
            player: 0,
            name: "A".into(),
            ai: false,
            left: false,
            slip,
        }
    }

    /// A car crossing the beams at a steady 20 m/s from 0.3 m before the start: every
    /// time is the distance over the speed, to well under a step, wherever in a step the
    /// beam is crossed.
    #[test]
    fn line_crossings_are_timed_within_the_step() {
        let speed = 20.0f32;
        // (The green 0.25 s before it leaves the beam: a 0.25 s reaction.)
        let leaves = 10.0 + f64::from(ROLLOUT / speed);
        let mut clock = Clock::new(leaves - 0.25);
        // Standing until 10 s.
        for _ in 0..5 {
            assert!(!clock.step(-ROLLOUT, 0.0, 10.0));
        }
        let (mut front, mut changes) = (-ROLLOUT, 0);
        for step in 1.. {
            if front > QUARTER + 5.0 {
                break;
            }
            let after = f64::from(step) * f64::from(STEP);
            front = (-f64::from(ROLLOUT) + f64::from(speed) * after) as f32;
            changes += usize::from(clock.step(front, speed, 10.0 + after));
        }
        let slip = clock.slip;
        assert!((slip.reaction.unwrap() - 0.25).abs() < 1e-4, "{slip:?}");
        for (mark, time) in MARKS.iter().zip(slip.marks) {
            let time = time.unwrap();
            assert!((time - mark / speed).abs() < 2e-4, "{mark} m at {time}");
        }
        assert_eq!(slip.speeds, [Some(speed); 2]);
        assert_eq!(changes, 6, "the start and five marks");
        assert!(!slip.red_light());
        assert!((slip.total().unwrap() - (0.25 + QUARTER / speed)).abs() < 3e-4);
        // Leaving before the green is a red light, timed all the same.
        let mut early = Clock::new(11.0);
        early.step(-ROLLOUT, 0.0, 10.0);
        early.step(-ROLLOUT + 0.6, 5.0, 10.0 + f64::from(STEP));
        let reaction = early.slip.reaction.unwrap();
        assert!(early.slip.red_light());
        assert!((reaction + 1.0 - STEP / 2.0).abs() < 1e-4, "{reaction}");
        // Rolling back and creeping within the beam is nothing.
        let mut still = Clock::new(11.0);
        for front in [-0.3, -0.35, -0.2, -0.01] {
            assert!(!still.step(front, 0.1, 10.0));
        }
        assert_eq!(still.slip, Slip::default());
    }

    #[test]
    fn the_first_over_the_line_wins_unless_they_left_early() {
        // Alone: nobody to beat.
        assert_eq!(judge(&[lane(Some(0.3), Some(15.0))]), (None, Verdict::Solo));
        // A holeshot: the slower car wins by leaving sooner.
        let (slow, quick) = (lane(Some(0.05), Some(15.2)), lane(Some(0.4), Some(15.0)));
        assert_eq!(
            judge(&[slow.clone(), quick.clone()]),
            (Some(0), Verdict::First)
        );
        assert_eq!(judge(&[quick.clone(), slow]), (Some(1), Verdict::First));
        // A red light loses, however quick.
        let red = lane(Some(-0.01), Some(12.0));
        assert_eq!(
            judge(&[red.clone(), quick.clone()]),
            (Some(1), Verdict::RedLight)
        );
        // (Even against one who doesn't finish.)
        assert_eq!(
            judge(&[lane(Some(0.2), None), red.clone()]),
            (Some(0), Verdict::RedLight)
        );
        // Both: the first to leave loses.
        let redder = lane(Some(-0.2), Some(12.0));
        assert_eq!(
            judge(&[red.clone(), redder.clone()]),
            (Some(0), Verdict::BothRed)
        );
        assert_eq!(judge(&[redder, red]), (Some(1), Verdict::BothRed));
        // One doesn't finish, or left; nobody does.
        let stuck = lane(Some(0.3), None);
        assert_eq!(
            judge(&[stuck.clone(), quick.clone()]),
            (Some(1), Verdict::Alone)
        );
        let gone = Lane {
            left: true,
            ..quick.clone()
        };
        assert_eq!(judge(&[quick.clone(), gone]), (Some(0), Verdict::Alone));
        assert_eq!(judge(&[stuck.clone(), stuck]), (None, Verdict::Nobody));
        let slip = Timeslip {
            lanes: vec![quick.clone(), lane(Some(0.1), Some(16.0))],
            winner: Some(0),
            verdict: Verdict::First,
        };
        assert_eq!(slip.text(), "A wins by 0.700 s (15.000 s against 16.000 s)");
    }

    #[test]
    fn the_tree_counts_three_ambers_down_to_the_green() {
        assert_eq!(Tree::at(-2.0), Tree::Staged { amber: None });
        assert_eq!(Tree::at(-1.4), Tree::Staged { amber: Some(0) });
        assert_eq!(Tree::at(-0.9), Tree::Staged { amber: Some(1) });
        assert_eq!(Tree::at(-0.1), Tree::Staged { amber: Some(2) });
        assert_eq!(Tree::at(0.0), Tree::Green);
        // The green comes after the cars settled and three ambers, not always as soon.
        let greens: Vec<f64> = (0..20)
            .map(|i| green(f64::from(i) * 7.3) - f64::from(i) * 7.3)
            .collect();
        let least = STAGING + AMBER * AMBERS as f64;
        assert!(
            greens
                .iter()
                .all(|&g| g >= least && g <= least + STAGING_SPREAD)
        );
        let spread = greens.iter().fold(0.0f64, |m, &g| m.max(g))
            - greens.iter().fold(9.0f64, |m, &g| m.min(g));
        assert!(spread > 0.5, "{greens:?}");
    }

    /// The repo's strip: straight, two lanes, a quarter mile and the shutdown zone, and
    /// cars staged in its lanes stand on the road with their front axles just before the
    /// beam.
    #[test]
    fn the_repos_strip_is_straight_and_wide_enough() {
        let terrain = Terrain::baked();
        let strip = strip();
        assert!(
            strip.length() >= QUARTER + SHUTDOWN_LEAST,
            "{}",
            strip.length()
        );
        assert!(strip.width >= 6.0);
        println!(
            "The strip: {} points, {:.0} m, {:.1} m wide, from {} towards {}",
            strip.line.len(),
            strip.length(),
            strip.width,
            strip.line[0],
            strip.point(QUARTER).0
        );
        let (start, way) = strip.point(0.0);
        let (finish, _) = strip.point(QUARTER);
        assert!((finish - start).normalize().dot(way) > 0.9995, "straight");
        for (s, right) in [(0.0, 1.0), (100.0, -2.0), (QUARTER, 0.5), (-3.0, 1.5)] {
            let (p, way) = strip.point(s);
            let p = p + Vec2::new(-way.y, way.x) * right;
            let (along, off) = strip.along(p);
            assert!(
                (along - s).abs() < 0.02 && (off - right).abs() < 0.02,
                "{s}: {along} {off}"
            );
        }
        let setup = crate::car::CarSetup::factory(crate::catalogue::builtin().start, 0);
        for lane in 0..LANES {
            let (at, yaw) = strip.stage(lane, setup.front_z);
            let car = Car::spawn_at(setup.clone(), &terrain, at.x, at.y, yaw);
            assert!(
                (strip.front(&car) + ROLLOUT).abs() < 0.02,
                "{}",
                strip.front(&car)
            );
            let (_, off) = strip.along(at);
            assert!((off - strip.lane_offset(lane)).abs() < 0.02);
            // Within its half of the road.
            assert!(off.abs() + setup.hull.half.x < strip.width / 2.0);
            assert!(off.abs() - setup.hull.half.x > 0.1, "clear of the middle");
        }
        // A strip that isn't: on a bend, off the roads.
        let bend = Strip::resolve(&terrain, Vec2::new(-139.7, 2305.7), 327.0);
        assert!(bend.unwrap_err().contains("turns"));
        let off = Strip::resolve(&terrain, Vec2::new(800.0, 2480.0), 0.0);
        assert!(off.unwrap_err().contains("from the nearest road"));
    }

    /// What the server shows of a run: the paint, the finish's banner and the tree in the
    /// world, its lamps lit as the tree goes on our car's timeline (staged, the ambers
    /// one after the other, green; red and no green for the lane that left early;
    /// nothing in a lane without a car), and the strip on the map, in the lobby too.
    #[test]
    fn the_strip_and_its_tree_are_shown() {
        use crate::events::round::{Game, Phase, Play, Round};
        use crate::events::view::{Clock, MapMark, ObjectKind, Rgba};
        use crate::events::views::{Viewer, view_of};
        use shown::*;
        let strip = strip();
        let mut events = crate::events::parse(LISTED).unwrap();
        events[0].strip = Some(strip.clone());
        let green = 200.0;
        let round = |lanes: Vec<Lane>| Round {
            event: 0,
            players: vec![0],
            host: 0,
            game: Game::Drag(Settings::default()),
            phase: Phase::Running {
                start: green - 5.0,
                play: Play::Drag(Run {
                    green,
                    lanes,
                    closes: green + LONGEST,
                }),
            },
            best: Vec::new(),
            ai_room: 0,
            preparing: false,
        };
        let catalogue = crate::catalogue::builtin();
        let view = |round: &Round| {
            view_of(&Viewer {
                round,
                player: 0,
                now: green,
                events: &events,
                course: None,
                strip: Some(&strip),
                gate_times: &std::collections::HashMap::new(),
                wrong_way: false,
                bots: &[],
                names: &std::collections::HashMap::new(),
                cars: &std::collections::HashMap::new(),
                catalogue: &catalogue,
            })
        };
        let solo = view(&round(vec![lane(None, None)]));
        let ids: Vec<u16> = solo.objects.iter().map(|o| o.id).collect();
        assert_eq!(
            ids,
            [
                START_ID,
                FINISH_LINE_ID,
                EIGHTH_ID,
                MIDDLE_ID,
                BANNER_ID,
                TREE_ID
            ]
        );
        // The lamps of a lane's column lit `since` the green: two pairs of stage lamps,
        // three ambers, green, red.
        let column = |view: &crate::events::view::View, lane: usize, since: f64| {
            let ObjectKind::LampTree { lamps, .. } = &view.objects[5].kind else {
                panic!();
            };
            let t = green + since;
            (lamps[lane * 9..lane * 9 + 9].iter())
                .map(|l| {
                    assert_eq!(l.lamp.on.clock, Clock::OurCar);
                    l.lamp.on.at <= t && l.lamp.off.is_none_or(|off| t < off.at)
                })
                .collect::<Vec<_>>()
        };
        let lit =
            |stage, a0, a1, a2, go, red| vec![stage, stage, stage, stage, a0, a1, a2, go, red];
        assert_eq!(
            column(&solo, 0, -3.0),
            lit(true, false, false, false, false, false)
        );
        assert_eq!(
            column(&solo, 0, -1.2),
            lit(true, true, false, false, false, false)
        );
        assert_eq!(
            column(&solo, 0, -0.7),
            lit(true, false, true, false, false, false)
        );
        assert_eq!(
            column(&solo, 0, -0.2),
            lit(true, false, false, true, false, false)
        );
        assert_eq!(
            column(&solo, 0, 0.1),
            lit(true, false, false, false, true, false)
        );
        assert_eq!(
            column(&solo, 1, 0.1),
            lit(false, false, false, false, false, false)
        );
        // The other lane left 0.3 s early: red from then on, no green.
        let red = view(&round(vec![lane(Some(0.4), None), lane(Some(-0.3), None)]));
        assert_eq!(
            column(&red, 1, -0.2),
            lit(true, false, false, true, false, true)
        );
        assert_eq!(
            column(&red, 1, 0.1),
            lit(true, false, false, false, false, true)
        );
        assert_eq!(
            column(&red, 0, 0.1),
            lit(true, false, false, false, true, false)
        );
        // Only the tree changed: the rest is as it was.
        assert_eq!(red.objects[..5], solo.objects[..5]);
        let ObjectKind::LampTree { lamps, .. } = &red.objects[5].kind else {
            panic!();
        };
        assert_eq!(lamps[8].lamp.color, Rgba::rgb(255, 20, 13));
        // The map: the strip to the finish, in the lobby too; nothing in the world there.
        let mut lobby = round(Vec::new());
        lobby.phase = Phase::Lobby { last: None };
        let lobby = view(&lobby);
        assert!(lobby.objects.is_empty());
        let [MapMark::Line { points, .. }] = &lobby.marks[..] else {
            panic!("{:?}", lobby.marks);
        };
        assert!((points[0].distance(points[1]) - QUARTER).abs() < 0.5);
    }

    /// The bar while a run is on: the tree's lamps as the tree goes (staged, the ambers
    /// one after the other, green; red and no green for the lane that left early), what
    /// to do, our reaction and times as they come, who won on the other's red light; the
    /// beeps at the ambers and the green, all on our car's timeline.
    #[test]
    fn the_bar_says_how_the_run_goes() {
        use crate::events::round::{Game, Phase, Play, Round};
        use crate::events::view::{Clock, HudLine, PieceKind, Sound, View};
        use crate::events::views::{Viewer, view_of};
        let green = 200.0;
        let start = green - 5.0;
        let slip = |reaction: Option<f32>, marks: [Option<f32>; 5]| Slip {
            reaction,
            marks,
            speeds: [marks[2].map(|_| 29.5), marks[4].map(|_| 36.4)],
        };
        let lanes = |slips: Vec<Slip>| -> Vec<Lane> {
            (slips.into_iter().enumerate())
                .map(|(i, slip)| Lane {
                    player: i as u32,
                    name: ["Anna", "Rolf"][i].into(),
                    ai: i == 1,
                    left: false,
                    slip,
                })
                .collect()
        };
        let catalogue = crate::catalogue::builtin();
        let view = |lanes: Vec<Lane>, player: u32| -> View {
            let round = Round {
                event: 0,
                players: vec![0, 1],
                host: 0,
                game: Game::Drag(Settings::default()),
                phase: Phase::Running {
                    start,
                    play: Play::Drag(Run {
                        green,
                        lanes,
                        closes: green + LONGEST,
                    }),
                },
                best: Vec::new(),
                ai_room: 0,
                preparing: false,
            };
            view_of(&Viewer {
                round: &round,
                player,
                now: green,
                events: &[],
                course: None,
                strip: None,
                gate_times: &std::collections::HashMap::new(),
                wrong_way: false,
                bots: &[],
                names: &std::collections::HashMap::new(),
                cars: &std::collections::HashMap::new(),
                catalogue: &catalogue,
            })
        };
        // What the bar says (the tree's lines say nothing) at `t` on every clock.
        let text = |view: &View, t: f64| -> Vec<String> {
            (view.hud.iter())
                .filter_map(|line: &HudLine| line.text_at(t))
                .filter(|text| !text.is_empty())
                .collect()
        };
        // A lane's lamps (staging, three ambers, green, red) lit at `t`.
        let lamps = |view: &View, lane: usize, t: f64| -> Vec<bool> {
            (view.hud[lane].pieces.iter())
                .flat_map(|piece| match &piece.kind {
                    PieceKind::Lamps(lamps) => lamps.clone(),
                    _ => Vec::new(),
                })
                .map(|lamp| t >= lamp.on.at && lamp.off.is_none_or(|off| t < off.at))
                .collect()
        };
        let marks = [
            Some(2.615),
            Some(7.223),
            Some(11.046),
            Some(14.356),
            Some(17.171),
        ];
        let won = view(
            lanes(vec![
                slip(Some(0.412), marks),
                slip(Some(-0.031), [Some(2.7), None, None, None, None]),
            ]),
            0,
        );
        assert_eq!(
            text(&won, green + 18.0),
            [
                "Reaction 0.412 s",
                "1/4 mile 17.171 s at 131 km/h",
                "You win: they left early",
                "[Leave the drag race]"
            ]
        );
        let lost = view(
            lanes(vec![
                slip(Some(0.412), marks),
                slip(Some(-0.031), [Some(2.7), None, None, None, None]),
            ]),
            1,
        );
        assert_eq!(
            text(&lost, green + 3.0),
            [
                "Red light: 0.031 s early",
                "60 ft 2.700 s",
                "3.0 s",
                "You lose: you left early",
                "[Leave the drag race]"
            ]
        );
        assert_eq!(
            lamps(&lost, 1, green - 0.2),
            [true, false, false, true, false, false]
        );
        assert_eq!(
            lamps(&lost, 1, green - 0.02),
            [true, false, false, true, false, true]
        );
        assert_eq!(
            lamps(&lost, 1, green + 0.1),
            [true, false, false, false, false, true]
        );
        assert_eq!(
            lamps(&lost, 0, green + 0.1),
            [true, false, false, false, true, false]
        );
        let staged = view(lanes(vec![slip(None, [None; 5])]), 0);
        assert_eq!(
            lamps(&staged, 0, green - 3.0),
            [true, false, false, false, false, false]
        );
        assert_eq!(
            lamps(&staged, 0, green - 1.2),
            [true, true, false, false, false, false]
        );
        assert_eq!(
            lamps(&staged, 0, green - 0.7),
            [true, false, true, false, false, false]
        );
        let say = |t| text(&staged, t);
        assert_eq!(say(start + 0.5), ["Staging…", "[Leave the drag race]"]);
        assert_eq!(
            say(green - 2.0),
            [
                "Staged: first gear, and go on the green",
                "[Leave the drag race]"
            ]
        );
        assert_eq!(say(green + 0.2), ["Go!", "[Leave the drag race]"]);
        let cues: Vec<(f64, Clock, Sound)> = (staged.cues.iter())
            .map(|cue| (cue.at.at - green, cue.at.clock, cue.sound))
            .collect();
        assert_eq!(
            cues,
            [
                (-1.5, Clock::OurCar, Sound::Count),
                (-1.0, Clock::OurCar, Sound::Count),
                (-0.5, Clock::OurCar, Sound::Count),
                (0.0, Clock::OurCar, Sound::Go)
            ]
        );
    }
}
