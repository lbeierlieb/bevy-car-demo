//! AI drivers (server side): a controller that drives a car round a race's course by the
//! same `DriverInput`s a player sends, so its car is simulated, judged and seen like any.
//!
//! Worked out once per round: the `Path` (the course's line resampled every `SPACING`,
//! smoothed within the road's width; a loop wraps round). Once per car: its `Profile`, the
//! speed it aims for at each point of the path, from the path's curvature and the grip its
//! tires have (`Grip::of`), times the driver's skill: `sqrt(a_lat / k)`, then a backward
//! pass for braking and a forward one for pulling away. Every step, `Brain::think` reads
//! the car's state and gives the step's input: pure pursuit at a look-ahead of
//! `LOOK_TIME × speed + LOOK_LEAST` with the yaw rate damped, turned into the steering axis
//! by the car's lock; a PI loop on the target speed, split into throttle and brake; ABS,
//! traction control and the automatic gearbox (`Brain::prepare`) on. At the start it's in
//! neutral like a player: it puts the car in gear during the countdown (`Car::hold`) and
//! goes a reaction time after the green light.

use std::sync::Arc;

use bevy::prelude::*;

use super::race::Course;
use crate::car::{Car, CarSetup, DriverInput};
use crate::sim::STEP;

/// The path's points are this far apart (m).
const SPACING: f32 = 2.0;
/// Smoothing passes over the resampled line, and how near the road's edge the smoothed
/// line may come (m, the car's middle).
const SMOOTHING: usize = 100;
const EDGE: f32 = 1.1;
/// The curvature at a point is the circle through the points this many before and after.
const CURVE_SPAN: usize = 3;
/// A sprint's path goes on straight past the finish this far (m), where the car stops.
const RUN_OUT: f32 = 120.0;
/// The highest speed aimed for (m/s): the car's own top speed is lower.
const TOP_SPEED: f32 = 75.0;
const G: f32 = 9.81;

/// Pure pursuit looks this far ahead: this many seconds at the car's speed, plus a least
/// distance (m).
const LOOK_TIME: f32 = 0.5;
const LOOK_LEAST: f32 = 3.0;
/// Looking farther for a point the car can reach (an arc no tighter than its lock turns):
/// by this much (m), up to this far.
const LOOK_STEP: f32 = 2.0;
const LOOK_MOST: f32 = 40.0;
/// Steering against the yaw rate beyond what the path asks for (rad of wheel angle per
/// rad/s).
const YAW_DAMPING: f32 = 0.06;
/// Steering back towards the path when off it (Stanley's way): `atan(gain × off /
/// (speed + least))` of wheel angle (rad).
const CROSS_TRACK: f32 = 1.5;
const CROSS_TRACK_SPEED: f32 = 3.0;
/// The speed loop: throttle or brake per m/s off the target, the integral's gain (pedal
/// per m/s off, per second) and its limit, and how far ahead (s at the car's speed) it
/// reads the target, for the pedals' lag.
const SPEED_P: f32 = 0.5;
const SPEED_I: f32 = 0.3;
const SPEED_I_MOST: f32 = 0.4;
const SPEED_AHEAD: f32 = 0.3;
/// The throttle eases off from the first to the second body slip angle (rad): the rear
/// stepping out.
const SLIDE_EASE: (f32, f32) = (0.08, 0.25);
/// The car is put in gear once the hold has less than this left (s).
const IN_GEAR_BEFORE: f32 = 2.0;
/// A gear press is repeated no sooner than this (s), if the gear didn't go in.
const SHIFT_AGAIN: f32 = 0.6;
/// Looking for the car's place along the path: this far back and ahead of where it was
/// (m) after the first look over the whole path.
const SEARCH_BACK: f32 = 20.0;
const SEARCH_AHEAD: f32 = 60.0;

/// A course's line as the AI drives it: points every `SPACING` metres, smoothed within the
/// road, each with the road's width and the signed curvature (1/m, positive turning left).
#[derive(Clone, Debug)]
pub struct Path {
    pub looped: bool,
    pub points: Vec<Vec2>,
    pub widths: Vec<f32>,
    pub curvature: Vec<f32>,
    /// The line's length (a loop's lap; a sprint's to the finish, without the run-out).
    pub length: f32,
}

impl Path {
    /// The path along `course`'s line.
    pub fn new(course: &Course) -> Self {
        Self::along(&course.line, &course.widths, course.looped)
    }

    /// The path along `line` (a loop's last point its first) with the road `widths`.
    pub fn along(line: &[Vec2], widths: &[f32], looped: bool) -> Self {
        let mut at = vec![0.0];
        for pair in line.windows(2) {
            at.push(at.last().unwrap() + pair[0].distance(pair[1]));
        }
        let length = at.last().copied().unwrap_or(0.0);
        let sample = |s: f32| {
            let i = at
                .partition_point(|&a| a <= s)
                .clamp(1, line.len().max(2) - 1)
                - 1;
            let span = (at[i + 1] - at[i]).max(1e-6);
            let t = ((s - at[i]) / span).clamp(0.0, 1.0);
            (
                line[i].lerp(line[i + 1], t),
                widths[i] + (widths[i + 1] - widths[i]) * t,
            )
        };
        if line.len() < 2 || length < SPACING * 4.0 {
            let p = line.first().copied().unwrap_or_default();
            return Self {
                looped: false,
                points: vec![p, p + Vec2::NEG_Y * SPACING],
                widths: vec![6.0; 2],
                curvature: vec![0.0; 2],
                length: SPACING,
            };
        }
        // Evenly spaced: a loop's points go round to just short of its start.
        let n = (length / SPACING).round().max(4.0) as usize;
        let step = length / n as f32;
        let count = if looped { n } else { n + 1 };
        let (mut points, mut road): (Vec<Vec2>, Vec<f32>) =
            (0..count).map(|i| sample(i as f32 * step)).unzip();
        let mut length = length;
        if !looped {
            // A run-out past the finish, straight on.
            let end = points[n];
            let way = (end - points[n - 1]).normalize_or(Vec2::NEG_Y);
            let width = road[n];
            for i in 1..=(RUN_OUT / step) as usize {
                points.push(end + way * step * i as f32);
                road.push(width);
            }
        } else {
            length = step * n as f32;
        }
        let centre = points.clone();
        let points = smooth(&centre, &road, looped);
        let curvature = curvatures(&points, looped);
        Self {
            looped,
            points,
            widths: road,
            curvature,
            length,
        }
    }

    /// The distance between points (m).
    pub fn spacing(&self) -> f32 {
        if self.looped {
            self.length / self.points.len() as f32
        } else {
            self.length / ((self.points.len() as f32 - 1.0) - (RUN_OUT / SPACING).floor()).max(1.0)
        }
    }

    /// The point index `i` stands for (round a loop, clamped on a sprint).
    fn index(&self, i: isize) -> usize {
        let n = self.points.len() as isize;
        if self.looped {
            i.rem_euclid(n) as usize
        } else {
            i.clamp(0, n - 1) as usize
        }
    }

    /// The point `s` metres along (round a loop; on a sprint from the start to the run-out's
    /// end).
    pub fn point(&self, s: f32) -> Vec2 {
        let f = s / self.spacing();
        let i = f.floor();
        let t = f - i;
        let (a, b) = (self.index(i as isize), self.index(i as isize + 1));
        self.points[a].lerp(self.points[b], if a == b { 0.0 } else { t })
    }

    /// The point of the path nearest `p` among those from `from` to `to` metres along, as
    /// metres along, and how far `p` is from it (m).
    fn nearest(&self, p: Vec2, from: f32, to: f32) -> (f32, f32) {
        let ds = self.spacing();
        let (first, last) = ((from / ds).floor() as isize, (to / ds).ceil() as isize);
        let mut best = (from.max(0.0), f32::INFINITY);
        for i in first..last {
            let (a, b) = (self.index(i), self.index(i + 1));
            if a == b {
                continue;
            }
            let (pa, pb) = (self.points[a], self.points[b]);
            let along = pb - pa;
            let t = ((p - pa).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let distance = pa.lerp(pb, t).distance(p);
            if distance < best.1 {
                best = ((i as f32 + t) * ds, distance);
            }
        }
        if self.looped {
            best.0 = best.0.rem_euclid(self.length);
        }
        best
    }
}

/// `points` smoothed (the corners of the road's line rounded off), each kept within the
/// road (`widths`) less `EDGE` of where it was.
fn smooth(points: &[Vec2], widths: &[f32], looped: bool) -> Vec<Vec2> {
    let n = points.len();
    let mut smoothed = points.to_vec();
    let mut next = smoothed.clone();
    for _ in 0..SMOOTHING {
        for i in 0..n {
            if !looped && (i == 0 || i == n - 1) {
                continue;
            }
            let (before, after) = if looped {
                ((i + n - 1) % n, (i + 1) % n)
            } else {
                (i - 1, i + 1)
            };
            let p = (smoothed[before] + smoothed[i] * 2.0 + smoothed[after]) / 4.0;
            // Within the road: as far from the centre line as its half width allows.
            let room = (widths[i] / 2.0 - EDGE).max(0.0);
            let off = p - points[i];
            next[i] = points[i] + off.clamp_length_max(room);
        }
        std::mem::swap(&mut smoothed, &mut next);
    }
    smoothed
}

/// The signed curvature at each of `points` (1/m, positive turning left as the car sees it;
/// the map's x is east and z south).
fn curvatures(points: &[Vec2], looped: bool) -> Vec<f32> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, c) = if looped {
                ((i + n - CURVE_SPAN) % n, (i + CURVE_SPAN) % n)
            } else {
                (i.saturating_sub(CURVE_SPAN), (i + CURVE_SPAN).min(n - 1))
            };
            if a == i || c == i {
                return 0.0;
            }
            let (pa, pb, pc) = (points[a], points[i], points[c]);
            // The circle through three points: k = 2 sin(angle at b) / |ac|, signed.
            let (u, v) = (pb - pa, pc - pb);
            let cross = u.x * v.y - u.y * v.x;
            let chord = pa.distance(pc).max(1e-3);
            // In the map frame (x east, z south) a left turn has a negative cross product.
            -2.0 * cross / (u.length() * v.length() * chord).max(1e-6)
        })
        .collect()
}

/// What a car's tires can do, as the AI reckons it: sideways and braking (m/s²), and
/// pulling away (m/s², what the driven wheels can put down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    pub lateral: f32,
    pub braking: f32,
    pub accel: f32,
}

/// Of the tires' peak friction, what the AI counts on sideways and braking: the road
/// isn't flat, the load moves across and along the car, and the tires aren't always warm.
const LATERAL_SHARE: f32 = 0.78;
const BRAKING_SHARE: f32 = 0.7;
const ACCEL_SHARE: f32 = 0.8;

impl Grip {
    /// Worked out from the car's tires and how its weight sits on them.
    pub fn of(setup: &CarSetup) -> Self {
        let friction = |front: bool| {
            let tire = &setup.axle(front).tire;
            let warmth = (1.0 + tire.compound.cold) / 2.0;
            tire.friction(setup.corner_mass(front) * G) * warmth
        };
        let (front, rear) = (friction(true), friction(false));
        let mu = front.min(rear);
        // The driven wheels' share of the weight.
        let shares = setup.engine.drive.shares();
        let litres = setup.tank.litres / 2.0;
        let front_weight = setup.front_weight_with(litres);
        let driven = (shares[0] + shares[1]).min(1.0) * front_weight
            + (shares[2] + shares[3]).min(1.0) * (1.0 - front_weight);
        Self {
            lateral: mu * G * LATERAL_SHARE,
            braking: mu * G * BRAKING_SHARE,
            accel: mu * G * ACCEL_SHARE * driven.min(1.0),
        }
    }

    /// Scaled by a driver's `skill` (1: all the AI counts on).
    pub fn times(self, skill: f32) -> Self {
        Self {
            lateral: self.lateral * skill,
            braking: self.braking * skill,
            accel: self.accel,
        }
    }
}

/// The speed aimed for at each point of a path (m/s), for a car with `grip`.
#[derive(Clone, Debug)]
pub struct Profile {
    pub speeds: Vec<f32>,
}

impl Profile {
    pub fn new(path: &Path, grip: Grip) -> Self {
        let n = path.points.len();
        let ds = path.spacing();
        let mut speeds: Vec<f32> = (path.curvature.iter())
            .map(|k| (grip.lateral / k.abs().max(1e-6)).sqrt().min(TOP_SPEED))
            .collect();
        if !path.looped {
            // Stopped at the run-out's end.
            speeds[n - 1] = 0.0;
        }
        // Braking for what's ahead: backwards, twice round a loop.
        let rounds = if path.looped { 2 } else { 1 };
        for k in (0..n * rounds).rev() {
            let i = k % n;
            let Some(after) = (if path.looped {
                Some((i + 1) % n)
            } else {
                (i + 1 < n).then_some(i + 1)
            }) else {
                continue;
            };
            let most = (speeds[after].powi(2) + 2.0 * grip.braking * ds).sqrt();
            speeds[i] = speeds[i].min(most);
        }
        // Pulling away no harder than the driven wheels can (a sprint from a standstill).
        if !path.looped {
            speeds[0] = speeds[0].min(3.0);
        }
        for k in 0..n * rounds {
            let i = k % n;
            let Some(before) = (if path.looped {
                Some((i + n - 1) % n)
            } else {
                i.checked_sub(1)
            }) else {
                continue;
            };
            let most = (speeds[before].powi(2) + 2.0 * grip.accel * ds).sqrt();
            speeds[i] = speeds[i].min(most);
        }
        Self { speeds }
    }

    /// The speed aimed for `s` metres along `path`.
    pub fn at(&self, path: &Path, s: f32) -> f32 {
        let f = s / path.spacing();
        let i = f.floor();
        let (a, b) = (path.index(i as isize), path.index(i as isize + 1));
        let t = if a == b { 0.0 } else { f - i };
        self.speeds[a] + (self.speeds[b] - self.speeds[a]) * t
    }
}

/// One AI driver at the wheel of one car: the path (shared by the round's drivers), its
/// car's speed profile, and what it keeps from step to step.
#[derive(Clone, Debug)]
pub struct Brain {
    pub path: Arc<Path>,
    pub profile: Profile,
    /// What it reckons the car's tires can do (its skill's share).
    pub grip: Grip,
    /// How long after the green light it goes (s).
    pub reaction: f32,
    /// Where it was along the path (m), once found.
    s: Option<f32>,
    /// Time since the green light (s), once the hold is over.
    since_green: Option<f32>,
    /// The speed loop's integral.
    integral: f32,
    /// Time since the last gear press (s).
    since_shift: f32,
}

impl Brain {
    /// A driver of a car built as `setup` on `path`, with `skill` (1: all the grip it
    /// reckons the tires have; less is slower) and `reaction` (s after the green light).
    pub fn new(path: Arc<Path>, setup: &CarSetup, skill: f32, reaction: f32) -> Self {
        let grip = Grip::of(setup).times(skill);
        let profile = Profile::new(&path, grip);
        Self {
            path,
            profile,
            grip,
            reaction,
            s: None,
            since_green: None,
            integral: 0.0,
            since_shift: SHIFT_AGAIN,
        }
    }

    /// Sets up the car the way the AI drives it: the automatic gearbox (the aids, ABS and
    /// traction control, come with every input).
    pub fn prepare(car: &mut Car) {
        car.drivetrain.automatic = true;
    }

    /// Where the car is along the path (m), as last found.
    pub fn along(&self) -> Option<f32> {
        self.s
    }

    /// The input for the car's next step, from its state now.
    pub fn think(&mut self, car: &Car) -> DriverInput {
        let dt = STEP;
        let path = &*self.path;
        let mut input = DriverInput {
            traction_control: true,
            abs: true,
            ..default()
        };
        let position = car.body.position.xz();
        let forward = (car.body.rotation * Vec3::NEG_Z)
            .xz()
            .normalize_or(Vec2::NEG_Y);
        let left = Vec2::new(forward.y, -forward.x);
        let speed = car.forward_speed();

        // Where along the path: near where it was, or anywhere the first time (or when it
        // was put far away).
        let (s, _) = match self.s {
            Some(s) => {
                let near = path.nearest(position, s - SEARCH_BACK, s + SEARCH_AHEAD);
                if near.1 < 25.0 {
                    near
                } else {
                    path.nearest(position, 0.0, path.length + RUN_OUT)
                }
            }
            None => path.nearest(position, 0.0, path.length + RUN_OUT),
        };
        self.s = Some(s);

        // The start: in gear during the countdown, off a reaction time after the green.
        self.since_shift += dt;
        if car.hold > 0.0 {
            self.since_green = None;
            self.integral = 0.0;
        } else {
            *self.since_green.get_or_insert(0.0) += dt;
        }
        let gear = car.drivetrain.selected_gear();
        if gear <= 0 && car.hold < IN_GEAR_BEFORE && self.since_shift >= SHIFT_AGAIN {
            input.shift = 1 - gear.min(0);
            self.since_shift = 0.0;
        }
        if !car.drivetrain.running {
            input.ignition_held = true;
        }
        let going = self.since_green.is_some_and(|t| t >= self.reaction);

        // Steering: pure pursuit from the rear axle to a point ahead on the path.
        let wheelbase = car.setup.rear_z - car.setup.front_z;
        let rear = position - forward * car.setup.rear_z;
        // A point the car can reach: farther ahead while the arc to it is tighter than the
        // car turns (else it would circle round it, as from a grid spot facing elsewhere).
        let tightest = car.setup.max_steer.tan() / wheelbase;
        let mut look = LOOK_TIME * speed.max(0.0) + LOOK_LEAST;
        let curvature = loop {
            let to = path.point(s + look) - rear;
            let (x, y) = (to.dot(forward), to.dot(left));
            let curvature = 2.0 * y / (x * x + y * y).max(1.0);
            if curvature.abs() <= tightest || look >= LOOK_MOST {
                break curvature;
            }
            look += LOOK_STEP;
        };
        let yaw_rate = car.body.angular_velocity.y;
        let wanted_yaw = speed * curvature;
        // Back towards the path when off it: how far to its left the car is.
        let ahead = path.point(s + 1.0) - path.point(s - 1.0);
        let side = Vec2::new(ahead.y, -ahead.x).normalize_or_zero();
        let off_left = (position - path.point(s)).dot(side);
        let back = (CROSS_TRACK * off_left / (speed.max(0.0) + CROSS_TRACK_SPEED)).atan();
        let wheel = (wheelbase * curvature).atan() - YAW_DAMPING * (yaw_rate - wanted_yaw) - back;
        input.steer = Some((wheel / car.setup.max_steer).clamp(-1.0, 1.0));

        // Pedals: a PI loop on the speed aimed for a little ahead.
        // No faster than the turn back to the path allows either (off it, or facing
        // elsewhere, as on a grid spot beside the road).
        let turn = (self.grip.lateral / curvature.abs().max(1e-6)).sqrt();
        let aimed = (self.profile.at(path, s + SPEED_AHEAD * speed.max(0.0))).min(turn);
        let error = aimed - speed;
        if going {
            self.integral =
                (self.integral + SPEED_I * error * dt).clamp(-SPEED_I_MOST, SPEED_I_MOST);
            let u = SPEED_P * error + self.integral;
            if u >= 0.0 {
                // Easing off while the car slides sideways (the rear stepping out).
                let sideways = car.body.velocity.xz().dot(left);
                let slip = (sideways.abs() / speed.abs().max(3.0)).atan();
                let ease =
                    (1.0 - (slip - SLIDE_EASE.0) / (SLIDE_EASE.1 - SLIDE_EASE.0)).clamp(0.0, 1.0);
                input.throttle = u.min(1.0) * ease;
            } else {
                input.brake = (-u).min(1.0);
            }
        } else {
            input.brake = 1.0;
        }
        input
    }
}

/// The AI drivers' names, by their place in a lobby's list (made up).
const NAMES: [&str; 16] = [
    "Rolf Ambery",
    "Tilda Vosk",
    "Emil Harrow",
    "Nadia Quell",
    "Bruno Fenk",
    "Ines Tamber",
    "Kasimir Dott",
    "Lene Sorrel",
    "Otto Brisk",
    "Vera Hallin",
    "Jonas Pell",
    "Mira Okonen",
    "Fritz Ommen",
    "Selma Rautio",
    "Anton Brede",
    "Greta Lind",
];

/// The trim a new AI driver drives (its place in `catalogue`'s): the start car's.
pub fn start_trim(catalogue: &crate::catalogue::Catalogue) -> u16 {
    let start = crate::items::trim_of(catalogue, catalogue.start, 0);
    (catalogue.trims.iter())
        .position(|trim| Some(trim) == start)
        .unwrap_or(0) as u16
}

/// What the AI driver in `slot` of a lobby's list is called.
pub fn name(slot: usize) -> String {
    NAMES[slot % NAMES.len()].to_string()
}

/// Each difficulty's skill (the share of the grip the profile counts on) and the
/// slowest reaction at the green light (s); a driver's are within `SKILL_SPREAD` and
/// `REACTION_SPREAD` below them, by a hash of the round and their slot.
const DIFFICULTY: [(f32, f32); 3] = [(0.78, 0.5), (0.88, 0.38), (0.96, 0.27)];
const SKILL_SPREAD: f32 = 0.03;
const REACTION_SPREAD: f32 = 0.12;

/// The skill and reaction time (s) of the AI driver in `slot` of a round (`round`: any
/// number telling rounds apart) at difficulty `level` (an index into
/// `race::DIFFICULTIES`).
pub fn skill(level: u8, round: u64, slot: usize) -> (f32, f32) {
    let (skill, reaction) = DIFFICULTY[usize::from(level).min(DIFFICULTY.len() - 1)];
    let hash = |salt: u64| {
        let h = (round ^ (slot as u64).rotate_left(17) ^ salt).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        (h >> 40) as f32 / (1u64 << 24) as f32
    };
    (
        skill * (1.0 + SKILL_SPREAD * (2.0 * hash(0x51) - 1.0)),
        reaction - REACTION_SPREAD * hash(0xa7),
    )
}

/// An AI driver on the server: the round's path, how good it is, and its brain once its
/// car is there (made for that car).
pub struct Bot {
    path: Arc<Path>,
    skill: f32,
    reaction: f32,
    brain: Option<Brain>,
}

impl Bot {
    pub fn new(path: Arc<Path>, skill: f32, reaction: f32) -> Self {
        Self {
            path,
            skill,
            reaction,
            brain: None,
        }
    }

    /// The input for `car`'s next step. The first time, the brain is made for the car and
    /// the car set up the AI's way (`Brain::prepare`).
    pub fn drive(&mut self, car: &mut Car) -> DriverInput {
        let brain = self.brain.get_or_insert_with(|| {
            Brain::prepare(car);
            Brain::new(self.path.clone(), &car.setup, self.skill, self.reaction)
        });
        brain.think(car)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::events::race::{COUNTDOWN, Course};
    use crate::terrain::Terrain;

    /// The RING test route, resolved along the roads.
    fn ring(terrain: &Terrain) -> Course {
        let mut events = crate::events::parse(crate::events::tests::RING).unwrap();
        crate::events::resolve(&mut events, terrain).unwrap();
        Course::new(&events[0].routes[0], 2)
    }

    /// How a car driven by the AI went round a course.
    #[derive(Debug)]
    struct Run {
        /// Each lap's time (s; the first from the green light).
        laps: Vec<f32>,
        /// The farthest the car's middle was from the road's centre line beyond the road's
        /// half width (m; negative: always on the road by that much).
        widest: f32,
        top_speed: f32,
        /// Time spent thinking, and the steps driven.
        thought: std::time::Duration,
        steps: u32,
    }

    /// The car built as `setup` driven round `course` from pole, with the countdown as the
    /// server has it, judged at the gates as the server does.
    fn race(terrain: &Terrain, course: &Course, setup: CarSetup, skill: f32, most: f32) -> Run {
        let (at, yaw) = course.grid(0);
        let mut car = Car::spawn_at(0, setup, terrain, at.x, at.y, yaw);
        car.drivetrain.neutral();
        car.parking_brake = false;
        car.hold = COUNTDOWN as f32;
        Brain::prepare(&mut car);
        let path = Arc::new(Path::new(course));
        let mut brain = Brain::new(path, &car.setup, skill, 0.3);
        let mut run = Run {
            laps: Vec::new(),
            widest: f32::NEG_INFINITY,
            top_speed: 0.0,
            thought: std::time::Duration::ZERO,
            steps: 0,
        };
        let (mut time, mut green, mut lap_start) = (0.0, None, 0.0);
        let mut passed = 0;
        let mut on_line = false;
        while passed < course.total() {
            let before = car.body.position.xz();
            let thinking = std::time::Instant::now();
            let input = brain.think(&car);
            run.thought += thinking.elapsed();
            run.steps += 1;
            car.drive(&input, STEP);
            crate::sim::step_car(&mut car, terrain, STEP);
            time += STEP;
            let p = car.body.position;
            assert!(p.is_finite(), "the simulation blew up at {time:.1} s");
            assert!(
                (car.body.rotation * Vec3::Y).y > 0.5,
                "rolled over at {time:.1} s, {p}"
            );
            if green.is_none() && car.hold <= 0.0 {
                green = Some(time);
                lap_start = time;
            }
            let Some(green) = green else { continue };
            // Gates as the server judges them.
            let gate = course.next(passed);
            if gate.crossed(before, p.xz()) {
                passed += 1;
                if course.ends_lap(passed) {
                    run.laps.push(time - lap_start);
                    lap_start = time;
                }
            }
            // On the road: the course's own line and widths, once on it (the grid can be
            // beside it).
            if let Some((along, _, off)) = course.nearest(p.xz(), 0.0, course.length()) {
                on_line |= off < 3.0;
                if on_line {
                    let half = course.point(along).2 / 2.0;
                    run.widest = run.widest.max(off - half);
                }
            }
            run.top_speed = run.top_speed.max(car.forward_speed());
            assert!(
                time - green < most,
                "not round in {most} s: {passed} gates of {}, {run:?}, at {p}",
                course.total()
            );
        }
        run
    }

    fn laps(trim: &str, setup: CarSetup, skill: f32) {
        let terrain = Terrain::baked();
        let course = ring(&terrain);
        let length = course.length();
        let run = race(&terrain, &course, setup, skill, 600.0);
        let flying = run.laps[1];
        println!(
            "{trim} on the ring ({length:.0} m): laps {:.1} s and {flying:.1} s ({:.0} km/h on \
             the flying lap), top {:.0} km/h, widest {:+.2} m past the road's half width, {:.1} µs \
             a step thinking",
            run.laps[0],
            length / flying * 3.6,
            run.top_speed * 3.6,
            run.widest,
            run.thought.as_secs_f64() * 1e6 / f64::from(run.steps)
        );
        // A sane pace, and on the road (its middle within the road and a little).
        assert!(length / flying * 3.6 > 45.0, "{trim}: {run:?}");
        assert!(run.widest < 1.0, "{trim}: {run:?}");
    }

    #[test]
    fn an_ai_driver_laps_the_ring() {
        let catalogue = crate::catalogue::builtin();
        let start = catalogue.start;
        laps("Vireo B16", CarSetup::factory(start, 0), 1.0);
    }

    /// The chassis called `name` in the built-in catalogue.
    fn chassis(name: &str) -> usize {
        (crate::catalogue::builtin().chassis.iter())
            .position(|chassis| chassis.name == name)
            .unwrap()
    }

    #[test]
    fn an_ai_driver_laps_the_ring_in_the_roadster() {
        laps("Merrow R80", CarSetup::factory(chassis("Merrow"), 0), 1.0);
    }

    /// Every factory car round the ring at the difficulties' skills (prints their laps).
    #[test]
    #[ignore]
    fn every_car_laps_the_ring() {
        for (index, chassis) in crate::catalogue::builtin().chassis.iter().enumerate() {
            for (option, engine) in chassis.engines.iter().enumerate() {
                for skill in [0.78, 0.88, 1.0] {
                    laps(
                        &format!("{} {engine} at skill {skill}", chassis.name),
                        CarSetup::factory(index, option),
                        skill,
                    );
                }
            }
        }
    }
}
