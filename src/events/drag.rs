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

use super::race::{AiDriver, Cars, DIFFICULTIES};
use crate::car::Car;
use crate::net::protocol::PlayerId;
use crate::net::wire::{Reader, Wire};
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
        let known = |trim: &mut u16| {
            if usize::from(*trim) >= trims {
                *trim = start;
            }
        };
        if let Some(driver) = &mut self.ai {
            known(&mut driver.trim);
        }
        if let Cars::Trim(trim) = &mut self.cars {
            known(trim);
        }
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

impl Wire for Strip {
    fn put(&self, out: &mut Vec<u8>) {
        self.line.put(out);
        self.width.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let strip = Self {
            line: r.get()?,
            width: r.get()?,
        };
        // (A line to walk, a width to halve: whatever a server sends.)
        let sane = strip.line.len() >= 2
            && strip.line.windows(2).all(|p| p[0].distance(p[1]) > 1e-3)
            && (1.0..100.0).contains(&strip.width);
        sane.then_some(strip)
    }
}

impl Wire for Settings {
    fn put(&self, out: &mut Vec<u8>) {
        self.cars.put(out);
        self.ai.put(out);
        self.ai_skill.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            cars: r.get()?,
            ai: r.get()?,
            ai_skill: r.get()?,
        })
    }
}

impl Wire for Slip {
    fn put(&self, out: &mut Vec<u8>) {
        self.reaction.put(out);
        self.marks.put(out);
        self.speeds.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            reaction: r.get()?,
            marks: r.get()?,
            speeds: r.get()?,
        })
    }
}

impl Wire for Lane {
    fn put(&self, out: &mut Vec<u8>) {
        self.player.put(out);
        self.name.put(out);
        self.ai.put(out);
        self.left.put(out);
        self.slip.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            player: r.get()?,
            name: r.get()?,
            ai: r.get()?,
            left: r.get()?,
            slip: r.get()?,
        })
    }
}

/// The lanes of a run or a slip, as read: two at most.
fn get_lanes(r: &mut Reader) -> Option<Vec<Lane>> {
    let lanes: Vec<Lane> = r.get()?;
    (lanes.len() <= LANES).then_some(lanes)
}

impl Wire for Run {
    fn put(&self, out: &mut Vec<u8>) {
        self.green.put(out);
        self.lanes.put(out);
        self.closes.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            green: r.get()?,
            lanes: get_lanes(r)?,
            closes: r.get()?,
        })
    }
}

impl Wire for Verdict {
    fn put(&self, out: &mut Vec<u8>) {
        let byte: u8 = match self {
            Self::Solo => 0,
            Self::First => 1,
            Self::RedLight => 2,
            Self::BothRed => 3,
            Self::Alone => 4,
            Self::Nobody => 5,
        };
        byte.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(match r.get::<u8>()? {
            0 => Self::Solo,
            1 => Self::First,
            2 => Self::RedLight,
            3 => Self::BothRed,
            4 => Self::Alone,
            5 => Self::Nobody,
            _ => return None,
        })
    }
}

impl Wire for Timeslip {
    fn put(&self, out: &mut Vec<u8>) {
        self.lanes.put(out);
        self.winner.put(out);
        self.verdict.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let slip = Self {
            lanes: get_lanes(r)?,
            winner: r.get()?,
            verdict: r.get()?,
        };
        (slip.winner)
            .is_none_or(|lane| usize::from(lane) < slip.lanes.len() && slip.lanes.len() == 2)
            .then_some(slip)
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
            let car = Car::spawn_at(0, setup.clone(), &terrain, at.x, at.y, yaw);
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
}
