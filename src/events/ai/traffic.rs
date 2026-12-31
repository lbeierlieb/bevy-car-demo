//! An AI car among the traffic (the hunt's and Infected's: a race has none with AI drivers):
//! `Brain::among` has the last word on where across the road it drives and how fast, over what
//! the round's other cars let it (`Brain::plan`, `evade`).
//!
//! Every `DECIDES` steps it plays forward a few ways to go on for the next `AHEAD` seconds
//! (`Way`): along its line, or on a lane of the road, or on that one only until it's past one of the
//! next cars ahead, each braking for what's in its way; if all of them end in a crash, slower
//! ones too. The one that gets on best without touching anything is taken, and played forward
//! again each step for how fast it may go. So overtaking, waiting for a gap, making room for one
//! that comes and squeezing past a queue are all the same choice.
//!
//! What traffic wants is only what one sees of it: one along the road keeps to its lane, but
//! signalling left it may turn across the rest of it; one coming onto the road or going across it
//! may turn into either lane, or stops before it if it still can.

use super::manoeuvre::{Pose, Shape};
use super::{Brain, CLEARANCE_SLOW, Other, Path, SEARCH_BACK, SIDE_MARGIN, SPACING, STEP, road_at};
use super::{SIDEWAYS, SIDEWAYS_ACCEL, across};
use bevy::prelude::*;

/// A traffic car as it is: its box, how high it stands (m) and what it signals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vehicle {
    pub car: Other,
    pub height: f32,
    /// Its left and right indicators.
    pub signals: [bool; 2],
}

/// Traffic this near (m) is minded: what comes the other way as fast as it does is met within
/// `AHEAD`.
pub const NEAR: f32 = 400.0;

/// It decides anew every so many steps, for so long ahead (s), looked at every so often (s).
const DECIDES: u32 = 6;
const AHEAD: f32 = 7.0;
const EVERY: f32 = 0.25;
/// No more than so many cars are looked at (those met first).
const MOST: usize = 12;
/// So many lanes are tried across the road and its verges.
const LANES: usize = 9;
/// The verge it may use slowly and fast (m past the edge), and up to which speed slowly (m/s).
const VERGE: (f32, f32) = (1.5, 0.3);
const VERGE_SPEED: (f32, f32) = (8.0, 20.0);
/// Along the road within this of its way (cosine), else it goes across.
const ALONG: f32 = 0.8;
/// Going across the road it may be on it for so long after it's over (s).
const SETTLES: f32 = 1.0;
/// One coming that signals left may cut into this side as far as here (m left of the middle).
const CUTS_IN: f32 = -1.0;
/// Slower than this (m/s) it's turning.
const CUTS_SLOW: f32 = 8.0;
/// One across the road stops before it braking no harder than this (m/s²).
const GIVES_WAY: f32 = 3.0;
/// Going no faster than this (m/s) it stands.
const STANDS: f32 = 1.0;
/// The gap it keeps to one that goes and to one that stands (m: room to pull out past it), and
/// how much more at speed (s).
const GAP: f32 = 2.5;
const GAP_STANDS: f32 = 7.0;
const GAP_TIME: f32 = 0.5;
/// How hard it brakes for one, of what its tires do.
const BRAKING: f32 = 0.85;
/// How much of its grip it uses in bends on a lane: running wide there meets someone.
const IN_BENDS: f32 = 0.9;
/// One that comes has the line make room for it so far before and after where they meet (m, and
/// of how far off that is still), and it gets there and back so fast (m across a metre along).
const ROOM: (f32, f32) = (6.0, 0.12);
const ROOM_SWINGS: f32 = 0.06;
/// Where the road's middle bends tighter than the first (1/m) it keeps nearer its line, where it bends as
/// tight as the second no farther off it than this (m): in a junction's turn the middle and the edges
/// say little of where the road is. So much farther off for each metre before and after that.
const TURNS: (f32, f32) = (0.04, 0.08);
const TURNS_OFF: f32 = 0.3;
const TURNS_SWINGS: f32 = 0.12;
/// The room beside one (m), more at speed (s).
const BESIDE: f32 = 0.5;
const BESIDE_TIME: f32 = 0.012;
/// Past one it's back before it once this far ahead of it (m), and this long at its speed (s).
const PAST: f32 = 3.0;
const PAST_TIME: f32 = 0.25;
/// What a way costs, in metres a second got on: a crash (and each m/s of it), each metre too
/// near something (nearer than `TOUCHES`, m, more at speed, s, is a crash), each metre from where
/// it's driving, and off its line.
const CRASH: f32 = 60.0;
const CRASH_SPEED: f32 = 4.0;
const CLOSE: f32 = 4.0;
const TOUCHES: f32 = 0.2;
const TOUCHES_TIME: f32 = 0.015;
const CHANGE: f32 = 0.4;
const OFF_LINE: f32 = 0.05;
/// What a crash into one of the round's cars counts beside one into traffic.
const MATES: f32 = 0.3;
/// And one with where a car may only turn to: where it can't stop any more, it goes there rather than
/// into the car itself.
const MAY: f32 = 0.4;
/// Slower ways tried where every other one crashes, of its speed.
const SLOWER: [f32; 5] = [0.85, 0.7, 0.5, 0.25, 0.0];
/// It thinks of falling in again behind each of so many cars ahead.
const PASTS: usize = 3;
/// Among traffic it moves across the road at most this fast: more by so much with its speed, up
/// to so much (m/s).
const ASIDE: (f32, f32) = (0.1, 3.5);
/// A second's movement sideways takes so much of a second's along (its wheels turn).
const SLIPS: f32 = 0.45;

/// A car as it's met along the path: how far along its middle is (m), how far left of the
/// road's middle, how fast it goes along and across it (m/s), and how far its box reaches along
/// and across (half, m).
#[derive(Clone, Copy, Debug)]
pub(super) struct Met {
    s: f32,
    lane: f32,
    speed: f32,
    across: f32,
    along: f32,
    wide: f32,
    /// It's there for so long (s).
    until: f32,
    /// One of the round's cars: `Brain::plan` minds how fast it goes.
    mate: bool,
    /// No car: the road one may turn into.
    may: bool,
}

/// Where across the road a way goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lane {
    /// Along its line, as far off it as the round's other cars have it.
    Line,
    /// Along its line, but on its own side where it meets one that comes.
    Room,
    /// So far left of the road's middle (m).
    At(f32),
}

/// A way to go on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Way {
    lane: Lane,
    /// Only until it's past this one, then on the right again.
    past: Option<Met>,
    most: f32,
}

impl Way {
    /// Whether it's on a lane of the road (else it's by its line).
    fn is_lane(&self, past: bool) -> bool {
        past || matches!(self.lane, Lane::At(_))
    }
}

/// What it keeps of the traffic from step to step.
#[derive(Clone, Debug, Default)]
pub(super) struct Among {
    /// The traffic near its path: how far along (m), and the car.
    pub near: Vec<(f32, Vehicle)>,
    met: Vec<Met>,
    way: Option<Way>,
    since: u32,
    /// Where across the road it is (m left of its middle) and how fast it goes across, on a lane.
    pub lane: Option<(f32, f32)>,
    /// How fast it takes the road's bends on a lane (m/s): from where along (m), every `SPACING`.
    bends: (f32, Vec<f32>),
    /// How far left of its path it may be there for those that come, and how fast where that
    /// takes it off its line (m/s).
    room: Vec<(f32, f32)>,
    /// How far off its line it may be there, for the road's tight turns (m; `TURNS`).
    turns: Vec<f32>,
    /// Where it is now (m left of the road's middle).
    #[cfg(test)]
    here: f32,
    /// What keeps it from going faster on its way.
    #[cfg(test)]
    why: &'static str,
    /// What of the brain's own limits does (`Brain::think`).
    #[cfg(test)]
    pub slows: &'static str,
    /// How long it's stood behind some (s), and where along the path the first of them is (m).
    pub waits: f32,
    pub behind: f32,
    /// The power of its car's engine for its weight (W/kg).
    pub power: f32,
    /// Whether it had to mind any in the last step.
    pub minds: bool,
}

impl Among {
    /// How fast it takes the road's bend `s` metres along the path on a lane (m/s).
    fn bend(&self, s: f32) -> f32 {
        let i = ((s - self.bends.0) / SPACING).max(0.0) as usize;
        self.bends.1.get(i).copied().unwrap_or(f32::INFINITY)
    }

    /// How far left of the path it may be there, and how fast (`room`).
    fn room(&self, s: f32) -> (f32, f32) {
        let i = ((s - self.bends.0) / SPACING).max(0.0) as usize;
        (self.room.get(i).copied()).unwrap_or((f32::INFINITY, f32::INFINITY))
    }

    /// How far off its line it may be there (`turns`).
    fn off_line(&self, s: f32) -> f32 {
        let i = ((s - self.bends.0) / SPACING).max(0.0) as usize;
        self.turns.get(i).copied().unwrap_or(f32::INFINITY)
    }
}

#[cfg(test)]
impl Among {
    pub fn what(&self, s: f32) -> String {
        let met = (self.met.iter()).map(|met| {
            format!(
                " [{}{:.0} m at {:.1}, {:.0} m/s{}]",
                match (met.mate, met.may) {
                    (true, _) => "mate ",
                    (_, true) => "may ",
                    _ => "",
                },
                met.s - s,
                met.lane,
                met.speed,
                if met.across == 0.0 {
                    String::new()
                } else {
                    format!(", {:.1} across", met.across)
                }
            )
        });
        let way = self.way.map_or("free".into(), |way| {
            format!(
                "{:?}{} most {:.0}",
                way.lane,
                if way.past.is_some() { " past" } else { "" },
                way.most
            )
        });
        let lane = self
            .lane
            .map_or(String::new(), |(lane, _)| format!(" lane {lane:.1}"))
            + &format!(" at {:.1}", self.here);
        format!(
            "{} {}{way}{lane}:{}",
            self.why,
            self.slows,
            met.collect::<String>()
        )
    }
}

/// How much of the verge it uses at `speed` (m/s).
fn verge(speed: f32) -> f32 {
    let t = (speed - VERGE_SPEED.0) / (VERGE_SPEED.1 - VERGE_SPEED.0);
    VERGE.0 + (VERGE.1 - VERGE.0) * t.clamp(0.0, 1.0)
}

impl Path {
    /// How far left of it the road's middle is `s` metres along.
    pub(super) fn middle(&self, s: f32) -> f32 {
        let (right, left) = self.edges_at(s);
        (right + left) / 2.0
    }

    /// How far along it a car at `p` is, looked for from `from` to `to` metres along, if it's by
    /// the road there.
    fn beside(&self, p: Vec2, from: f32, to: f32) -> Option<f32> {
        /// Looked at every so many points first.
        const COARSE: usize = 8;
        let index = |s: f32| self.index(((s - self.first) / self.step).floor() as isize);
        let near = (index(from)..=index(to)).step_by(COARSE).min_by(|&a, &b| {
            let far = |i: usize| self.points[i].distance_squared(p);
            far(a).total_cmp(&far(b))
        })?;
        let window = COARSE as f32 * SPACING;
        if self.points[near].distance(p) > window + ROADSIDE {
            return None;
        }
        let near = self.first + near as f32 * self.step;
        let (s, far) = self.nearest(p, near - window, near + window);
        (far < ROADSIDE).then_some(s)
    }
}

/// How far apart a car as it stands and another's box are (m, about: along the axes of either).
pub(super) fn apart(shape: &Shape, pose: &Pose, other: &Other) -> f32 {
    let to = other.at - (pose.rear + pose.forward * shape.ahead);
    let (c, n) = (
        other.forward.dot(pose.forward).abs(),
        other.forward.perp_dot(pose.forward).abs(),
    );
    let gap = |way: Vec2, mine: f32, theirs: f32| to.dot(way).abs() - mine - theirs;
    let (long, wide) = (other.half_length, other.half_width);
    let across = other.forward.perp();
    [
        gap(pose.forward, shape.half.x, long * c + wide * n),
        gap(pose.forward.perp(), shape.half.y, long * n + wide * c),
        gap(other.forward, long, shape.half.x * c + shape.half.y * n),
        gap(across, wide, shape.half.x * n + shape.half.y * c),
    ]
    .into_iter()
    .fold(f32::NEG_INFINITY, f32::max)
}

/// So far off its line (m) a car is still by its road, or about to come onto it.
const ROADSIDE: f32 = 40.0;

/// Which of the `traffic` is by `path`, looked for from the car at `s` on, and how far along;
/// `level` says whether one at a height stands on the path's road there.
pub(super) fn near(
    path: &Path,
    s: f32,
    traffic: &[Vehicle],
    level: impl Fn(f32, f32) -> bool,
    into: &mut Vec<(f32, Vehicle)>,
) {
    into.clear();
    into.extend(traffic.iter().filter_map(|vehicle| {
        let along = path.beside(vehicle.car.at, s - SEARCH_BACK, s + NEAR)?;
        level(along, vehicle.height).then_some((along, *vehicle))
    }));
}

impl Met {
    /// Puts a traffic car by the path at `s` among those `met`, with where it's about to be.
    fn of(path: &Path, (s, vehicle): (f32, &Vehicle), met: &mut Vec<Self>) {
        let car = &vehicle.car;
        let (point, way, side) = path.frame(s);
        let (c, n) = (car.forward.dot(way).abs(), car.forward.perp_dot(way).abs());
        let (right, left) = path.edges_at(s);
        let at = (car.at - point).dot(side);
        let lane = at - (right + left) / 2.0;
        let (mut speed, mut across) = (car.velocity.dot(way), car.velocity.dot(side));
        let (along, wide) = (
            car.half_length * c + car.half_width * n,
            car.half_length * n + car.half_width * c,
        );
        let half = (left - right) / 2.0;
        let out = lane.abs() - wide - half;
        if c > ALONG && out < 1.0 {
            across = 0.0;
        } else if out > 0.0 {
            // (Beside the road: it matters only if it comes onto it.)
            let comes = -across * lane.signum();
            if comes <= 0.0 || comes * comes < 2.0 * GIVES_WAY * out {
                return;
            }
        }
        if speed.abs() < 0.3 {
            speed = 0.0;
        }
        let this = Self {
            s,
            lane,
            speed,
            across,
            along,
            wide,
            until: f32::INFINITY,
            mate: false,
            may: false,
        };
        met.push(this);
        let mut may = |right: f32, left: f32, until: f32| {
            met.push(Self {
                lane: (right + left) / 2.0,
                across: 0.0,
                wide: (left - right) / 2.0,
                until,
                may: true,
                ..this
            });
        };
        if vehicle.signals == [true, false] {
            let way = car.forward.dot(way);
            if way > ALONG && lane + wide < half {
                // (Turning left it goes all across the road there.)
                may(lane - wide, half, f32::INFINITY);
            } else if way < -ALONG && speed < 0.0 {
                // (One coming that turns left cuts into this side. Slow, it's about to go across all
                // of it; standing, it lets one by.)
                let turns = (-CUTS_SLOW..-STANDS).contains(&speed);
                let reach = if turns { -half } else { CUTS_IN };
                if reach < lane - wide {
                    may(reach, lane + wide, f32::INFINITY);
                }
            }
        }
        // (Coming onto the road or going across it, it may turn into either lane: until that's
        // settled all of the road before it is its.)
        if across != 0.0 {
            let on = across.signum();
            let (tail, edge) = ((lane * on - wide).max(-half), half);
            if edge > tail {
                let until = (edge - lane * on).max(0.0) / across.abs() + SETTLES;
                let (a, b) = (on * tail, on * edge);
                may(a.min(b), a.max(b), until);
            }
        }
    }

    /// How far along and how far left of the road's middle it is in `t` seconds.
    fn at(&self, t: f32) -> (f32, f32) {
        (self.s + self.speed * t, self.lane + self.across * t)
    }
}

/// The car whose way it is, as it is now.
#[derive(Clone, Copy)]
struct Me {
    s: f32,
    /// How far left of its path.
    left: f32,
    speed: f32,
    half: Vec2,
    /// The tightest it turns (m).
    radius: f32,
    /// How far off its line the round's other cars have it (m).
    line: f32,
}

impl Me {
    /// How far it gets to one side within `metres` of driving, in two arcs.
    fn turns_out(&self, metres: f32) -> f32 {
        let r = 1.4 * self.radius;
        let sin = (metres / (2.0 * r)).clamp(0.0, 1.0);
        2.0 * r * (1.0 - (1.0 - sin * sin).sqrt())
    }
}

/// What a way played forward comes to: less is better; how fast the traffic lets it go now
/// (m/s), and whether it ends in a crash.
struct Play {
    cost: f32,
    goes: f32,
    /// Someone in its way keeps it to that, not a bend.
    #[cfg_attr(not(test), expect(dead_code, reason = "for the measuring runs"))]
    held: bool,
    crashes: bool,
}

/// Whether at `s`, going `speed`, it's past `met` as that is in `t` seconds.
fn is_past(me: &Me, met: &Met, s: f32, speed: f32, t: f32) -> bool {
    let room = PAST + PAST_TIME * met.speed.max(0.0).min(speed);
    s > met.at(t).0 + met.along + me.half.x + room
}

/// How fast the offset moves at most at `speed` (m/s).
pub(super) fn sideways(speed: f32) -> f32 {
    (SIDEWAYS.0 + ASIDE.0 * speed)
        .min(ASIDE.1)
        .min(SLIPS * speed)
}

impl Brain {
    /// Where across the road it goes and how fast at most (m/s) with the traffic by its path
    /// (`among.near`), at `my_left` of it at `speed`; `most`: what the round's other cars let it.
    /// Nothing changes where no traffic is near.
    pub(super) fn among(
        &mut self,
        path: &Path,
        (s, my_left, speed): (f32, f32, f32),
        me: &Other,
        most: f32,
    ) -> f32 {
        let mut among = std::mem::take(&mut self.among);
        among.met.clear();
        for (along, vehicle) in &among.near {
            Met::of(path, (*along, vehicle), &mut among.met);
        }
        // (Those met first.)
        let soon = |met: &Met| {
            let ahead = met.s - s;
            if ahead < 0.0 {
                -ahead
            } else {
                ahead * 20.0 / (20.0 + speed - met.speed).max(5.0)
            }
        };
        among.met.retain(|met| {
            let ahead = met.s - s;
            ahead > -(met.along + me.half_length + 8.0)
        });
        among.met.sort_by(|a, b| soon(a).total_cmp(&soon(b)));
        among.met.truncate(MOST);
        among.minds = !among.met.is_empty();
        if !among.minds {
            (among.way, among.lane, among.waits) = (None, None, 0.0);
            self.among = among;
            return most;
        }
        // (Those after it are `evade`'s.)
        for seen in self.seen.iter().filter(|_| self.evades.is_none()) {
            if among.met.len() >= MOST + 8 {
                break;
            }
            let at = s + seen.ahead;
            among.met.push(Met {
                s: at,
                lane: seen.left - path.middle(at),
                speed: seen.speed,
                across: 0.0,
                along: seen.along,
                wide: seen.across,
                until: f32::INFINITY,
                mate: true,
                may: false,
            });
        }
        let me = Me {
            s,
            left: my_left,
            speed: speed.max(0.0),
            half: Vec2::new(me.half_length, me.half_width),
            radius: self.radius,
            line: self.wanted,
        };
        #[cfg(test)]
        {
            among.here = my_left - path.middle(s);
        }
        among.since += 1;
        if among.way.is_none() || among.since >= DECIDES {
            among.since = 0;
            self.bends(path, s, me.speed, &mut among);
            self.room_for(path, &me, &mut among);
            among.way = Some(self.decide(path, &me, &among, most));
        }
        let mut way = among.way.unwrap();
        // (The one it's getting past, as it is now.)
        if let Some(met) = &mut way.past {
            met.s += met.speed * STEP;
            let now = (among.met.iter())
                .filter(|now| !now.mate && (now.s - met.s).abs() < 5.0)
                .min_by(|a, b| (a.s - met.s).abs().total_cmp(&(b.s - met.s).abs()));
            *met = *now.unwrap_or(met);
        }
        among.way = Some(way);
        let play = self.play(path, &me, &among, &way, most, Some(1));
        let go = play.goes;
        #[cfg(test)]
        {
            among.why = match (play.goes < me.speed + 2.0, play.held) {
                (false, _) => "open",
                (true, true) => "held",
                (true, false) => "bend",
            };
        }
        // Where the way has it a little on, as an offset from its line.
        let at = s + (0.5 * me.speed).max(4.0);
        let past = (way.past).is_some_and(|met| is_past(&me, &met, s, me.speed, 0.0));
        let target = self.target(path, &me, &among, &way, past, (at, me.speed));
        self.verge = self.verge.max(verge(me.speed));
        // (On a lane it keeps its place across the road as the line goes from side to side.)
        among.lane = if !way.is_lane(past) {
            self.wanted = target;
            None
        } else {
            let here = self.offset - path.middle(s);
            let (mut lane, mut rate) = among.lane.unwrap_or((here, 0.0));
            let to_go = target - path.middle(at) - lane;
            let most = sideways(me.speed);
            let wants = (2.0 * SIDEWAYS_ACCEL * to_go.abs()).sqrt().min(most) * to_go.signum();
            let change = SIDEWAYS_ACCEL * STEP;
            rate += (wants - rate).clamp(-change, change);
            lane += rate * STEP;
            let (right, left) = road_at(path, s, me.half.y, verge(me.speed));
            lane = (lane + path.middle(s)).clamp(right, left) - path.middle(s);
            self.wanted = lane + path.middle(s);
            Some((lane, rate))
        };
        // Standing behind some of it.
        let stood = among.waits;
        among.waits = 0.0;
        if speed < STANDS
            && go < STANDS
            && let Some(first) = (among.met.iter())
                .filter(|met| !met.mate && met.s > s && met.s - s < 40.0)
                .min_by(|a, b| a.s.total_cmp(&b.s))
        {
            among.waits = stood + STEP;
            among.behind = first.s;
        }
        self.among = among;
        go.min(most)
    }

    /// How fast it takes the road's own bends from `s` on (`Among::bends`), and how near its line it
    /// keeps in them (`Among::turns`).
    fn bends(&self, path: &Path, s: f32, speed: f32, among: &mut Among) {
        /// The bend at a point is the circle's through those so many before and after it.
        const SPAN: isize = 4;
        let braking = 2.0 * self.grip.braking * BRAKING * SPACING;
        let from = ((s - path.first) / path.step).floor() as isize;
        let far = (speed * AHEAD).max(60.0);
        let count = (far / SPACING) as usize;
        let (into, turns) = (&mut among.bends, &mut among.turns);
        into.0 = path.first + from as f32 * path.step;
        into.1.clear();
        turns.clear();
        into.1.extend((0..count).map(|i| {
            let at = |k: isize| path.centre[path.index(from + i as isize + k)];
            let (a, b, c) = (at(-SPAN), at(0), at(SPAN));
            let sides = a.distance(b) * b.distance(c) * a.distance(c);
            let bend = 2.0 * (b - a).perp_dot(c - a).abs() / sides.max(1.0);
            let hold = path.going.hold[path.index(from + i as isize)];
            let open = (TURNS.1 - bend) / (TURNS.1 - TURNS.0);
            turns.push(if open >= 1.0 {
                f32::INFINITY
            } else {
                TURNS_OFF + path.widths[path.index(from + i as isize)] / 2.0 * open.max(0.0)
            });
            (IN_BENDS * self.grip.lateral * hold / bend.max(1e-4)).sqrt()
        }));
        for i in (0..count.saturating_sub(1)).rev() {
            let next = into.1[i + 1];
            into.1[i] = into.1[i].min((next * next + braking).sqrt());
        }
        let swings = TURNS_SWINGS * SPACING;
        for i in 1..count {
            turns[i] = turns[i].min(turns[i - 1] + swings);
        }
        for i in (0..count.saturating_sub(1)).rev() {
            turns[i] = turns[i].min(turns[i + 1] + swings);
        }
    }

    /// Where the line has to make room for those that come, and how fast it goes there
    /// (`Among::room`).
    fn room_for(&self, path: &Path, me: &Me, among: &mut Among) {
        let mut room = std::mem::take(&mut among.room);
        room.clear();
        room.resize(among.bends.1.len(), (f32::INFINITY, f32::INFINITY));
        let from = among.bends.0;
        for met in &among.met {
            if met.mate || met.speed > -STANDS || met.across != 0.0 {
                continue;
            }
            let gap = met.s - me.s;
            let share = me.speed.max(3.0) / (me.speed.max(3.0) - met.speed);
            let there = me.s + gap.max(0.0) * share;
            let reach = met.along + me.half.x + ROOM.0 + ROOM.1 * gap.max(0.0);
            let limit = met.lane - met.wide - me.half.y - BESIDE - BESIDE_TIME * 40.0;
            for (i, (left, _)) in room.iter_mut().enumerate() {
                let s = from + i as f32 * SPACING;
                let past = ((s - there).abs() - reach).max(0.0);
                if past * ROOM_SWINGS < 8.0 {
                    *left = left.min(path.middle(s) + limit + past * ROOM_SWINGS);
                }
            }
        }
        // (Off its line it takes the road's own bends.)
        let braking = 2.0 * self.grip.braking * BRAKING * SPACING;
        for i in (0..room.len()).rev() {
            let own = if room[i].0 < me.line - 0.15 {
                among.bends.1[i]
            } else {
                f32::INFINITY
            };
            let next = room.get(i + 1).map_or(f32::INFINITY, |next| next.1);
            room[i].1 = own.min((next * next + braking).sqrt());
        }
        among.room = room;
    }

    /// The best way to go on now.
    fn decide(&self, path: &Path, me: &Me, among: &Among, most: f32) -> Way {
        let at = me.s + (me.speed * 1.0).max(6.0);
        let (right, left) = path.edges_at(at);
        let half = (left - right) / 2.0;
        let out = (half - me.half.y - SIDE_MARGIN + verge(me.speed)).max(0.0);
        // Those it catches up first, and its own side once it's past one of them.
        let mut pasts: [Option<Met>; PASTS] = [None; PASTS];
        let mut after = f32::NEG_INFINITY;
        for past in pasts.iter_mut() {
            *past = (among.met.iter())
                .filter(|met| met.s > after && met.speed > -STANDS && met.across == 0.0)
                .filter(|met| !met.mate && !is_past(me, met, me.s, me.speed, 0.0))
                .min_by(|a, b| a.s.total_cmp(&b.s))
                .copied();
            after = past.map_or(f32::INFINITY, |met| met.s + 1.0);
        }
        let now = among.way;
        let lanes = (0..LANES).map(|i| -out + 2.0 * out * i as f32 / (LANES - 1) as f32);
        let kept = now.and_then(|way| match way.lane {
            Lane::At(lane) => Some(lane.clamp(-out, out)),
            Lane::Line | Lane::Room => None,
        });
        let mut best = (
            Way {
                lane: Lane::Line,
                past: None,
                most: f32::INFINITY,
            },
            f32::INFINITY,
        );
        let mut crashes = false;
        let here = me.left - path.middle(me.s);
        let mut tries = |most_of: f32| {
            let top = if most_of.is_finite() {
                most_of * me.speed
            } else {
                f32::INFINITY
            };
            let lanes = (lanes.clone().chain(kept)).map(Lane::At);
            for lane in [Lane::Line, Lane::Room].into_iter().chain(lanes) {
                for past in std::iter::once(None).chain(pasts.into_iter().flatten().map(Some)) {
                    let way = Way {
                        lane,
                        past,
                        most: top,
                    };
                    let play = self.play(path, me, among, &way, most, None);
                    let mut cost = play.cost;
                    let goes = match lane {
                        Lane::Line => me.line - path.middle(at),
                        Lane::Room => me.line.min(among.room(at).0) - path.middle(at),
                        Lane::At(lane) => {
                            cost += OFF_LINE * (lane - (me.line - path.middle(at))).abs();
                            lane
                        }
                    };
                    let was = kept.unwrap_or(here);
                    cost += CHANGE * (goes - was).abs();
                    if cost < best.1 {
                        (best, crashes) = ((way, cost), play.crashes);
                    }
                }
            }
            crashes
        };
        if tries(f32::INFINITY) {
            for share in SLOWER {
                tries(share);
            }
        }
        best.0
    }

    /// Where `way` has it `s` metres along (left of its line).
    fn target(
        &self,
        path: &Path,
        me: &Me,
        among: &Among,
        way: &Way,
        past: bool,
        (s, speed): (f32, f32),
    ) -> f32 {
        let (right, left) = road_at(path, s, me.half.y, verge(speed));
        let off = among.off_line(s);
        let (right, left) = (
            right.max(me.line - off).min(left),
            left.min(me.line + off).max(right),
        );
        match way.lane {
            Lane::At(lane) if !past => (path.middle(s) + lane).clamp(right, left),
            Lane::Line if !past => me.line.clamp(right, left),
            Lane::Room if !past => me.line.min(among.room(s).0).clamp(right, left),
            _ => {
                let (edge_right, edge_left) = path.edges_at(s);
                (path.middle(s) - (edge_left - edge_right) / 4.0).clamp(right, left)
            }
        }
    }

    /// What `way` comes to; `steps`: only so many of it.
    fn play(
        &self,
        path: &Path,
        me: &Me,
        among: &Among,
        way: &Way,
        most: f32,
        steps: Option<usize>,
    ) -> Play {
        let steps = steps.unwrap_or((AHEAD / EVERY) as usize);
        let braking = self.grip.braking * BRAKING;
        let (mut s, mut left, mut speed) = (me.s, me.left, me.speed);
        let mut cost = 0.0;
        let (mut goes, mut held) = (f32::INFINITY, false);
        let mut past = false;
        let mut gone = 0.0;
        // (It runs into where one may turn to.)
        let mut might = false;
        for step in 0..steps {
            let t = step as f32 * EVERY;
            past |= (way.past).is_some_and(|met| is_past(me, &met, s, speed, t));
            // (Across the road on a lane, off its line else.)
            let lane = way.is_lane(past);
            let zero = |s: f32| if lane { path.middle(s) } else { 0.0 };
            let look = s + (0.5 * speed).max(3.0);
            let target = self.target(path, me, among, way, past, (look, speed)) - zero(look);
            let here = left - zero(s);
            // How fast what's in its way lets it go.
            let mut top = way.most;
            for met in &among.met {
                let (at, _) = met.at(t);
                let gap = at - s - met.along - me.half.x;
                if met.mate || at < s || gap > 250.0 {
                    continue;
                }
                let closing = (speed - met.speed).max(1.5);
                let time = gap.max(0.0) / closing;
                if t + time > met.until {
                    continue;
                }
                let (there, theirs) = met.at(t + time);
                let theirs = path.middle(there) + theirs;
                // (Where it'll be across the road by then.)
                let wants =
                    self.target(path, me, among, way, past, (there, speed)) - zero(there) - here;
                let can = across(time, ASIDE.1).min(me.turns_out((speed * time).max(gap)));
                let mine = zero(there) + here + wants.clamp(-can, can);
                let clear = me.half.y + met.wide + CLEARANCE_SLOW * 0.6;
                if (mine - theirs).abs() >= clear {
                    continue;
                }
                let lead = met.speed.max(0.0);
                let keeps = if lead < STANDS { GAP_STANDS } else { GAP };
                let gap = if met.speed < -STANDS {
                    gap * speed.max(1.0) / closing.max(1.0)
                } else {
                    gap
                };
                let stops = (lead * lead + 2.0 * braking * (gap - keeps).max(0.0)).sqrt();
                let keeping =
                    lead + 0.6 * (gap - keeps - GAP_TIME * speed * f32::from(lead > STANDS));
                top = top.min(stops.min(keeping.max(0.0)));
            }
            if step == 0 {
                goes = top;
            }
            let ahead = s + 0.3 * speed;
            let bends = if lane {
                among.bend(ahead)
            } else if way.lane == Lane::Room {
                among.room(ahead).1
            } else {
                f32::INFINITY
            };
            if step == 0 {
                held = goes < bends;
                goes = goes.min(bends);
            }
            let top = (top.min(most).min(bends)).min(self.profile.at(path, ahead));
            let pull = self.grip.accel.min(among.power / speed.max(1.0));
            let a = ((top - speed) / 0.4).clamp(-self.grip.braking, pull);
            let was = (s, left, speed);
            speed = (speed + a * EVERY).max(0.0);
            s += (was.2 + speed) / 2.0 * EVERY;
            let rate = sideways((was.2 + speed) / 2.0);
            // (It has to begin to first.)
            let moves = rate * EVERY * if step == 0 { 0.5 } else { 1.0 };
            left = zero(s) + here + (target - here).clamp(-moves, moves);
            // What it touches on the way there (looked at where it's nearest).
            for met in among.met.iter().filter(|met| t < met.until) {
                let (a, lane_a) = met.at(t);
                let (b, lane_b) = met.at(t + EVERY);
                let (from, to) = (a - was.0, b - s);
                let reach = met.along + me.half.x;
                if from.min(to) > reach + 0.5 || from.max(to) < -reach - 0.5 {
                    continue;
                }
                let share = if from * to < 0.0 {
                    from / (from - to)
                } else if from.abs() < to.abs() {
                    0.0
                } else {
                    1.0
                };
                let mine = was.1 + (left - was.1) * share;
                let there = a + (b - a) * share;
                let theirs = path.middle(there) + lane_a + (lane_b - lane_a) * share;
                let beside = (mine - theirs).abs() - me.half.y - met.wide;
                let weight = if met.mate { MATES } else { 1.0 };
                let closing = (was.2 - met.speed).abs().max(met.across.abs());
                if beside < (TOUCHES + TOUCHES_TIME * closing).min(BESIDE) {
                    // (Run into from behind, it isn't the one that crashes.)
                    let theirs = to < 0.0 && met.speed > speed;
                    let into = CRASH + CRASH_SPEED * closing;
                    let into = if theirs { 0.2 * into } else { into };
                    let crash = weight * (into + 20.0 * (1.0 - t / AHEAD));
                    if met.may {
                        cost += if might { 0.0 } else { MAY * crash };
                        might = true;
                        continue;
                    }
                    cost += crash;
                    return Play {
                        cost: cost - gone / AHEAD,
                        goes,
                        held,
                        crashes: true,
                    };
                }
                let room = BESIDE + BESIDE_TIME * closing;
                cost += weight * CLOSE * (room - beside).max(0.0);
            }
            gone = s - me.s;
        }
        Play {
            cost: cost - gone / AHEAD,
            goes,
            held,
            crashes: might,
        }
    }
}

#[cfg(test)]
mod tests;
