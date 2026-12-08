//! Lanes on the motorway's carriageways (one-way roads of two lanes or more; user's
//! decisions: drivers drive their speed in the right lane, overtake a slower one in the
//! lane to its left and go back right).
//!
//! A driver on a carriageway is in one of its lanes (`Lanes::lane`: 0 the through lane,
//! the right one; 1 and on those left of it; -1 the merge or exit lane's path, which is
//! the through lane where that lane is closed). Its path stays where it is (the through
//! lane, or the merge or exit lane where `choices` takes it there); its lane is an offset
//! on top of it, as the overtaking offset on two-way roads (`Driver::front`), worked out
//! from the lanes beside the path at each point (`Path::beside`), so it follows the lanes
//! where they move. A change moves it over in `Temperament::change` seconds (eased, only
//! as fast as it moves on), signalling; while changing it keeps its distance to what's in
//! either lane.
//!
//! Every `LOOK` it decides whether to change by MOBIL (Kesting, Treiber, Helbing 2007),
//! with the intelligent driver model's accelerations: a change is safe if the new follower
//! wouldn't have to brake harder than the driver's `Temperament::safe` (and neither car is
//! beside it), and worth it if it gains more than `Temperament::threshold` plus what it
//! costs the others times its `Temperament::politeness` (asymmetric, as Kesting's rule for
//! keeping right: moving left what the new follower loses, moving right what the old one
//! gains); keeping right is a bias (`Temperament::keep`) for the lane to the right. No overtaking on the right (German
//! rules, an assumption): above `V_CRIT` a driver doesn't pass a slower one in the lane
//! to its left, it keeps its distance to it as to its own leader (`left_leader`). Players'
//! cars count by where they are and how fast they go; nobody counts on them braking.

use super::network::{Across, MOST_LEFT};
use super::{Driver, Path, Temperament, Vehicle, overtaking::left};

/// How often a driver looks whether to change lanes (s), and how long it stays in a lane
/// after a change before looking again (s).
const LOOK: f32 = 0.5;
const SETTLE: f32 = 3.0;
/// Below this speed a driver may pass a slower one on its left (m/s; 60 km/h: queues).
pub(super) const V_CRIT: f32 = 60.0 / 3.6;
/// A car is in a lane if its middle is this near the lane's (m), so one between two lanes
/// is in both.
const BAND: f32 = 2.2;
/// The cars a driver looks at to change lanes: this far ahead and behind (m).
const SEE_AHEAD: f32 = 150.0;
const SEE_BEHIND: f32 = 120.0;
/// A change wants at least this gap to the car ahead and behind in the lane it goes to
/// (m, bumper to bumper), and the lane to go on this long at its speed (s).
const LEAST_GAP: f32 = 2.0;
const LANE_AHEAD: f32 = 4.0;
/// A change moves over no faster than it moves on: at full pace from this speed (m/s).
const FULL_PACE: f32 = 8.0;
/// How far ahead the path's bend is judged for where the lanes behind are (m).
const BEHIND_CHORD: f32 = 40.0;

/// The lanes indexed from -1 (`Lanes::lane`).
const LANES: usize = MOST_LEFT + 2;

/// A driver's lane on a carriageway, and the change it's making.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lanes {
    /// -1 the merge or exit lane's path, 0 the through lane, 1 and on those to its left.
    pub lane: i8,
    /// Changing from this lane, this far over (0 to 1).
    pub change: Option<(i8, f32)>,
    /// How long until it looks again (s).
    pub look: f32,
}

impl Lanes {
    pub fn new(lane: i8) -> Self {
        Self {
            lane,
            change: None,
            look: LOOK,
        }
    }

    /// The indicators it shows: the side it's moving to.
    pub fn indicators(&self) -> Option<[bool; 2]> {
        let (from, _) = self.change?;
        Some([self.lane > from, self.lane < from])
    }

    /// How far left of the path it drives at a point where the lanes beside are `across`
    /// and the path is `own` left of the through lane (m).
    pub fn offset(&self, (across, own): (Across, f32)) -> f32 {
        let to = middle(&across, self.lane);
        let at = match self.change {
            Some((from, t)) => {
                let from = middle(&across, from);
                from + (to - from) * smooth(t)
            }
            None => to,
        };
        at - own
    }

    /// The lanes it keeps its distance in: the one it's in, and while changing the one it
    /// came from.
    pub fn following(&self) -> [i8; 2] {
        [self.lane, self.change.map_or(self.lane, |(from, _)| from)]
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far left of the through lane lane `lane`'s middle is (m); a lane left of those
/// there, a lane's width farther on.
pub(super) fn middle(across: &Across, lane: i8) -> f32 {
    match lane {
        i8::MIN..=-1 => across.swap,
        0 => 0.0,
        n => {
            let n = n as usize;
            let left = usize::from(across.left);
            if n <= left {
                across.lefts[n - 1]
            } else {
                let last = if left == 0 {
                    0.0
                } else {
                    across.lefts[left - 1]
                };
                last + (n - left) as f32 * crate::lanes::LANE
            }
        }
    }
}

/// How far left of the path lane `lane`'s middle is at the path's point `k` (m).
pub(super) fn lane_offset(path: &Path, lane: i8, k: usize) -> f32 {
    match (path.beside.get(k), path.own.get(k)) {
        (Some(across), Some(&own)) => middle(across, lane) - own,
        _ => 0.0,
    }
}

/// The intelligent driver model's acceleration for a driver of temperament `temper` going
/// `v` and liking `wanted`, behind `leader` (its gap and speed), if any.
pub(super) fn idm(temper: &Temperament, v: f32, wanted: f32, leader: Option<(f32, f32)>) -> f32 {
    let mut a = temper.acceleration * (1.0 - (v / wanted.max(0.1)).powi(4));
    if let Some((gap, speed)) = leader {
        a -= temper.acceleration * (temper.wanted_gap(v, speed) / gap.max(0.1)).powi(2);
    }
    a.max(-20.0)
}

/// The nearest car ahead and behind in each lane (-1 first): which, its gap (bumper to
/// bumper, m) and its speed along the path; and whether one is beside the driver
/// (overlapping it along the way).
#[derive(Default)]
struct Around {
    ahead: [Option<(usize, f32, f32)>; LANES],
    behind: [Option<(usize, f32, f32)>; LANES],
    beside: [bool; LANES],
}

impl Around {
    /// What's around `vehicles[me]`, whose front axle is `along` the path (`wheelbase`
    /// ahead of its rear one), in the lanes there (the merge or exit lane where it's
    /// open); behind it, lanes on the arc the path bends on ahead.
    fn of(path: &Path, along: f32, (vehicles, me): (&[Vehicle], usize), wheelbase: f32) -> Self {
        let mut around = Around::default();
        let mine = &vehicles[me];
        let centre = along - wheelbase / 2.0;
        let first = path.at.partition_point(|&a| a <= along);
        let (point, direction) = path.point(centre);
        // The path's bend just ahead (rad per m, to the right), for where the lanes behind
        // are: on the same arc.
        let (_, ahead) = path.point(centre + BEHIND_CHORD);
        let bend = direction.angle_to(ahead) / BEHIND_CHORD;
        let here = path.beside(centre);
        for (j, other) in vehicles.iter().enumerate() {
            if j == me
                || other.realm != mine.realm
                || other.at.distance_squared(mine.at) > SEE_AHEAD * SEE_AHEAD
            {
                continue;
            }
            // Along the path from the driver's middle, left of it, the lanes there.
            let to = other.at - point;
            let mut placed = None;
            if to.dot(direction) >= 0.0 {
                for k in first.saturating_sub(1)..path.points.len().saturating_sub(1) {
                    let start = path.at[k] - centre;
                    if start > SEE_AHEAD {
                        break;
                    }
                    let d = path.points[k + 1] - path.points[k];
                    let t = (other.at - path.points[k]).dot(d) / d.length_squared().max(1e-6);
                    if !(0.0..=1.0).contains(&t) && k + 2 < path.points.len() {
                        continue;
                    }
                    let t = t.clamp(0.0, 1.0);
                    let q = path.points[k] + d * t;
                    let x = start + t * (path.at[k + 1] - path.at[k]);
                    let side = left(d.normalize_or_zero()).dot(other.at - q);
                    let lanes = (path.beside.get(k).copied(), path.own.get(k).copied());
                    if let (Some(across), Some(own)) = lanes {
                        placed = Some((x, side, (across, own), d.normalize_or_zero()));
                    }
                    break;
                }
            }
            let (x, side, (across, own), along_dir) = match placed {
                Some(p) => p,
                None => {
                    let x = to.dot(direction);
                    if x < -SEE_BEHIND {
                        continue;
                    }
                    let side = left(direction).dot(to) + bend * x * x / 2.0;
                    (x, side, here, direction)
                }
            };
            let speed = other.velocity.dot(along_dir);
            let reach = other.half_length + mine.half_length;
            for lane in -1..=(across.left as i8) {
                if lane < 0 && across.open < 0.5 {
                    continue;
                }
                if (side - (middle(&across, lane) - own)).abs() > BAND {
                    continue;
                }
                let i = (lane + 1) as usize;
                if x.abs() < reach {
                    around.beside[i] = true;
                } else if x > 0.0 {
                    let gap = x - reach;
                    if around.ahead[i].is_none_or(|(_, g, _)| gap < g) {
                        around.ahead[i] = Some((j, gap, speed));
                    }
                } else {
                    let gap = -x - reach;
                    if around.behind[i].is_none_or(|(_, g, _)| gap < g) {
                        around.behind[i] = Some((j, gap, speed));
                    }
                }
            }
        }
        around
    }

    fn ahead(&self, lane: i8) -> Option<(usize, f32, f32)> {
        self.ahead[(lane + 1) as usize]
    }

    fn behind(&self, lane: i8) -> Option<(usize, f32, f32)> {
        self.behind[(lane + 1) as usize]
    }
}

/// How a car we don't know the mind of drives, for MOBIL: a middling driver (liking at
/// least what it goes and the limit).
fn someone() -> Temperament {
    Temperament::keen(1.0)
}

/// A driver's step on a carriageway (`along` its path, liking `allowed`): keeps its lane
/// or changes it, and moves on with a change it's making.
pub(super) fn lanes(
    driver: &mut Driver,
    path: &Path,
    (vehicles, me): (&[Vehicle], usize),
    wheelbase: f32,
    allowed: f32,
    dt: f32,
) {
    let along = driver.along;
    let v = driver.speed;
    let Some(mut state) = driver.lanes else {
        return;
    };
    let (across, _) = path.beside(along);
    // Moving over: as fast as the temperament likes, no faster than it moves on.
    if let Some((from, t)) = state.change {
        let pace = (v / FULL_PACE).min(1.0) / driver.temper.change;
        let t = t + pace * dt;
        state.change = (t < 1.0).then_some((from, t));
        if state.change.is_none() {
            state.look = SETTLE;
        }
        driver.lanes = Some(state);
        return;
    }
    // A lane that ends (fewer lanes on): over to the right, whatever.
    if state.lane > across.left as i8 {
        state.change = Some((state.lane, 0.0));
        state.lane = across.left as i8;
        driver.lanes = Some(state);
        return;
    }
    state.look -= dt;
    if state.look > 0.0 || state.lane < 0 {
        driver.lanes = Some(state);
        return;
    }
    state.look = LOOK;
    let around = Around::of(path, along, (vehicles, me), wheelbase);
    let temper = driver.temper;
    let limit = path.limits[path.at.partition_point(|&a| a <= along).saturating_sub(1)];
    let lane = state.lane;
    // Its acceleration in a lane: behind that lane's leader, and above `V_CRIT` not
    // passing one slower in the lane left of it.
    let gap = |l: i8| around.ahead(l).map(|(_, g, s)| (g, s));
    let own = |l: i8| {
        let mut a = idm(&temper, v, allowed, gap(l));
        if v > V_CRIT
            && l >= 0
            && let Some((_, g, s)) = around.ahead(l + 1)
            && s < v
        {
            a = a.min(idm(&temper, v, allowed, Some((g, s))));
        }
        a
    };
    let now = own(lane);
    // What the followers do: behind it (`behind`, its gap and speed) or behind `ahead`.
    let follow = |(_, g, s): (usize, f32, f32), ahead: Option<(f32, f32)>, me_too: bool| {
        let leader = if me_too {
            Some((g, v))
        } else {
            ahead.map(|(ag, speed)| (g + 2.0 * vehicles[me].half_length + ag, speed))
        };
        idm(&someone(), s, s.max(limit), leader)
    };
    let mut best: Option<(f32, i8)> = None;
    for to in [lane + 1, lane - 1] {
        if to < 0 || to > across.left as i8 || around.beside[(to + 1) as usize] {
            continue;
        }
        // The lane goes on far enough.
        let (ahead, _) = path.beside(along + LANE_AHEAD * v.max(10.0));
        if to > ahead.left as i8 {
            continue;
        }
        let leader = around.ahead(to);
        if leader.is_some_and(|(_, g, _)| g < LEAST_GAP) {
            continue;
        }
        let new = own(to);
        // The new follower: safe, and (moving left) what it loses; moving right, what the
        // old one gains (Kesting's asymmetric rule: those in the lane to the right don't
        // count on passing).
        let mut others = 0.0;
        if let Some(n) = around.behind(to) {
            let player = !vehicles[n.0].traffic;
            let after = follow(n, None, true);
            let safe = if player {
                temper.safe.min(1.0)
            } else {
                temper.safe
            };
            if n.1 < LEAST_GAP || after < -safe {
                continue;
            }
            if to > lane {
                others += after - follow(n, gap(to), false);
            }
        }
        if to < lane
            && let Some(o) = around.behind(lane)
        {
            others += follow(o, gap(lane), false) - follow(o, None, true);
        }
        let keep = if to > lane { temper.keep } else { -temper.keep };
        let gain = new - now + temper.politeness * others - temper.threshold - keep;
        if gain > 0.0 && best.is_none_or(|(g, _)| gain > g) {
            best = Some((gain, to));
        }
    }
    if let Some((_, to)) = best {
        state.change = Some((lane, 0.0));
        state.lane = to;
    }
    driver.lanes = Some(state);
}
