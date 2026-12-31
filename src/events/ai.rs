//! AI drivers (server side): a controller that drives a car round a race's course by the
//! same `DriverInput`s a player sends, so its car is simulated, judged and seen like any.
//!
//! Worked out once per route (the server, when its events are on the map): the `Path`, the
//! racing line (`racing_line`: the line of least curvature within the road less the
//! widest car and `LINE_MARGIN`, clear of houses, trees and fences; where it's slow and a
//! reference car is quicker for it, over the drivable ground beside the road too,
//! `verge`; a loop wraps round), and what the ground under it is like (`Going`). Once per
//! car: its `Profile`, the speed it aims for at each point of the path, from the path's
//! curvature and the grip its tires have (`Grip::of`) on that ground, times the driver's
//! skill: `sqrt(a_lat / k)`, then a backward pass for braking and a forward one for
//! pulling away (what the bend leaves of the grip). Every step, `Brain::think` reads the
//! car's state and gives the
//! step's input: the path's own bend plus pure pursuit at a look-ahead of
//! `LOOK_TIME × speed + LOOK_LEAST` for what's off it, with the yaw rate damped, turned
//! into the steering axis by the car's lock; a PI loop on the target speed, split into
//! throttle and brake (easing off as the car slides or turns quicker than meant); ABS,
//! traction control and the automatic gearbox (`Brain::prepare`) on. At the start it's in
//! neutral like a player: it puts the car in gear during the countdown (`Car::hold`) and
//! goes a reaction time after the green light.

use crate::maths;
use std::sync::Arc;

use bevy::prelude::*;

use super::race::{Barrier, Course};
use crate::car::{Button, Car, CarSetup, DriverInput};
use crate::physics::G;
use crate::physics::collision::{Obb, Obstacles};
use crate::physics::rigid_body::RigidBody;
use crate::physics::surface::Surface;
use crate::sim::STEP;
use crate::terrain::Terrain;

mod lock;
pub use lock::Turns;
mod attack;
pub mod chase;
mod dodge;
mod front;
mod hold;
mod hunt;
mod hunted;
mod infected;
mod links;
mod manoeuvre;
pub mod net;
pub mod roam;
pub mod traffic;
mod verge;

/// The path's points are this far apart (m).
const SPACING: f32 = 2.0;
/// The racing line keeps the widest car's side this far from the road's edge (m).
pub const LINE_MARGIN: f32 = 0.5;
/// Sweeps of the least-curvature solve, and its over-relaxation.
const LINE_SWEEPS: usize = 400;
const LINE_RELAX: f32 = 1.9;
/// The curvature at a point is the circle through the points this many before and after.
const CURVE_SPAN: usize = 3;
/// A sprint's path goes on straight past the finish this far (m), where the car stops.
const RUN_OUT: f32 = 120.0;
/// The highest speed aimed for (m/s): the car's own top speed is lower.
const TOP_SPEED: f32 = 75.0;

/// Pure pursuit looks this far ahead: this many seconds at the car's speed, plus a least
/// distance (m).
const LOOK_TIME: f32 = 0.5;
const LOOK_LEAST: f32 = 3.0;
/// Looking farther for a point the car can reach (an arc no tighter than its lock turns):
/// by this much (m), up to this far.
const LOOK_STEP: f32 = 2.0;
const LOOK_MOST: f32 = 40.0;
/// The path's own bend is steered by while facing within this of its way (the cosine), read
/// this far ahead (s at the car's speed).
const FEED_FACING: f32 = 0.7;
const FEED_LEAD: f32 = 0.1;
/// Steering against the yaw rate beyond what the path asks for (rad of wheel angle per
/// rad/s).
const YAW_DAMPING: f32 = 0.12;
/// Steering back towards the path when off it (Stanley's way): `atan(gain × off /
/// (speed + least))` of wheel angle (rad).
const CROSS_TRACK: f32 = 1.5;
const CROSS_TRACK_SPEED: f32 = 3.0;
/// The cross-track term counts where the car will be this long ahead (s) at the speed it
/// moves across the path (less the offset's own): moving across to another offset (round
/// a car), it straightens up before it's there instead of running on past it.
const DRIFT_LEAD: f32 = 0.5;
/// Staying off its offset (understeering through a long bend), it holds as much more wheel
/// as the steering back would add up to in this long (s), up to so much (rad), from this
/// speed on (m/s); not from what it's off while the offset moves faster than this (m/s).
const TRIM_TIME: f32 = 3.0;
const TRIM_MOST: f32 = 0.02;
const TRIM_FROM: f32 = 35.0;
const TRIM_MOVING: f32 = 0.1;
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
/// Likewise from the first to the second yaw rate beyond what it steers for (rad/s).
const YAW_EASE: (f32, f32) = (0.15, 0.4);
/// At full lock and turning so much slower than it means to (rad/s: from the first on, all at the
/// second), a car on its way at will gives no gas: it runs wide over its front wheels. Not below the
/// first of these speeds, and fully from the second (m/s).
const WIDE_EASE: (f32, f32) = (0.1, 0.35);
const WIDE_SPEED: (f32, f32) = (5.5, 7.5);
/// The car is put in gear once the hold has less than this left (s).
const IN_GEAR_BEFORE: f32 = 2.0;
/// A gear press is repeated no sooner than this (s), if the gear didn't go in.
const SHIFT_AGAIN: f32 = 0.6;
/// A driver takes this long (s) from a crash until it turns the ignition (pressed at once,
/// the engine still spinning would catch as if it had never been off).
const NOTICES: f32 = 0.8;
/// It cranks a stopped engine this long (s) before it counts as one that won't start, and
/// meanwhile brakes below this speed (m/s; faster it rolls on).
const START_GIVE_UP: f32 = 8.0;
const STARTING_ROLLS: f32 = 3.0;
/// Looking for the car's place along the path: this far back and ahead of where it was
/// (m) after the first look over the whole path.
const SEARCH_BACK: f32 = 20.0;
const SEARCH_AHEAD: f32 = 60.0;

/// A course's line as the AI drives it: points about every `SPACING` metres along the
/// course (nearer each other where the line cuts a bend), each with the road's width and
/// the signed curvature (1/m, positive turning left).
/// Metres along it count from the course's start: a sprint's path begins before it, on
/// the road its grid stands on (negative), and goes on past the finish along the road.
#[derive(Clone, Debug)]
pub struct Path {
    pub looped: bool,
    pub points: Vec<Vec2>,
    pub widths: Vec<f32>,
    pub curvature: Vec<f32>,
    /// How far right and left of each point (m, the car's middle; negative: right) the
    /// line keeps `KEEP_OFF` from the houses, trees and fences near it, as far as they
    /// shut the road (infinite where nothing does; zero where the line itself is nearer).
    pub clear: Vec<(f32, f32)>,
    /// How far right and left of each point (m, negative: right) the road's edges are,
    /// across the road's line near it (at a sharp corner, where the roads meet).
    pub edges: Vec<(f32, f32)>,
    /// How far right and left of each point (m, negative: right) the ground the line may
    /// use goes: the road, and where it's slow its verges (`verge::beside`).
    pub ground: Vec<(f32, f32)>,
    /// What the ground is like under the line at each point (`Going`).
    pub going: Going,
    /// What the line for a car that needs more room is made from (`for_car`): the road's
    /// own line at each point, and how far past its edges right and left the ground is
    /// drivable (m, where it's slow).
    centre: Vec<Vec2>,
    verges: Vec<(f32, f32)>,
    /// The line's length (a loop's lap; a sprint's from the start to the finish).
    pub length: f32,
    /// Where along it the first point is (m: a sprint's run-in, negative).
    first: f32,
    /// The distance between points (m).
    step: f32,
    /// Its first point is reached at speed (a stretch of a way driven on, `roam`), not from
    /// standing.
    rolling: bool,
    /// How high its road is at its first point (m), where that's known: else it begins on the
    /// lowest surface there.
    level: Option<f32>,
}

impl Path {
    /// The racing line along `course`'s roads for cars up to `half_width` (m, half their
    /// box's width), clear of what stands on `terrain` (its houses, trees and fences where
    /// they reach into the road). A sprint's begins on the road its grid is on
    /// (`run_in`) and goes on along the road past the finish (`run_out`).
    pub fn new(course: &Course, terrain: &Terrain, half_width: f32) -> Self {
        Self::build(course, terrain, half_width, true)
    }

    /// The same, staying on the road: what cutting the corners is measured against.
    #[cfg(test)]
    fn on_the_road(course: &Course, terrain: &Terrain, half_width: f32) -> Self {
        Self::build(course, terrain, half_width, false)
    }

    /// `new`; with `cuts`, the line may leave the road inside the bends.
    fn build(course: &Course, terrain: &Terrain, half_width: f32, cuts: bool) -> Self {
        let (before, (after, open)) = if course.looped {
            (Vec::new(), (Vec::new(), 0.0))
        } else {
            (run_in(course, terrain), run_out(course, terrain))
        };
        let looped = course.looped;
        let (line, widths) = unfolded(&course.line, &course.widths, looped);
        let Some(sampled) = resample(&line, &widths, looped, &before, (&after, open)) else {
            let p = course.line.first().copied().unwrap_or_default();
            return Self {
                looped: false,
                points: vec![p, p + Vec2::NEG_Y * SPACING],
                widths: vec![6.0; 2],
                curvature: vec![0.0; 2],
                clear: vec![(f32::NEG_INFINITY, f32::INFINITY); 2],
                edges: vec![(-3.0, 3.0); 2],
                ground: vec![(-3.0, 3.0); 2],
                going: Going::even(2, SPACING),
                centre: vec![p, p + Vec2::NEG_Y * SPACING],
                verges: vec![(0.0, 0.0); 2],
                length: SPACING,
                first: 0.0,
                step: SPACING,
                rolling: false,
                level: None,
            };
        };
        let Sampled {
            points: centre,
            road,
            length,
            first,
            step,
        } = sampled;
        let barriers = super::race::barrier_obstacles(&course.barriers, terrain);
        let Line {
            points,
            walls: clear,
            edges,
            ground,
            verges,
        } = racing_line(
            (&centre, &road),
            half_width,
            looped,
            terrain,
            &barriers,
            cuts,
            &Bound::default(),
        );
        let curvature = curvatures(&points, looped);
        let going = Going::of(&points, looped, terrain);
        Self {
            looped,
            points,
            widths: road,
            curvature,
            clear,
            edges,
            ground,
            going,
            centre,
            verges,
            length,
            first,
            step,
            rolling: false,
            level: None,
        }
    }

    /// The distance between points (m).
    pub fn spacing(&self) -> f32 {
        self.step
    }

    /// Where along the path its first point is (m; before a sprint's start, negative).
    pub fn first(&self) -> f32 {
        self.first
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

    /// The point `s` metres along (round a loop; on a sprint from the run-in's beginning to
    /// the run-out's end, straight on from there).
    pub fn point(&self, s: f32) -> Vec2 {
        let f = (s - self.first) / self.step;
        let last = self.points.len() - 1;
        if !self.looped && f > last as f32 {
            let (a, b) = (self.points[last - 1], self.points[last]);
            return b + (b - a).normalize_or_zero() * (f - last as f32) * self.step;
        }
        let i = f.floor();
        let t = f - i;
        let (a, b) = (self.index(i as isize), self.index(i as isize + 1));
        self.points[a].lerp(self.points[b], if a == b { 0.0 } else { t })
    }

    /// The point `s` metres along, the way the path goes there and its left (unit).
    pub fn frame(&self, s: f32) -> (Vec2, Vec2, Vec2) {
        let way = (self.point(s + 1.0) - self.point(s - 1.0)).normalize_or(Vec2::NEG_Y);
        (self.point(s), way, Vec2::new(way.y, -way.x))
    }

    /// `values` (one per point) at `s` metres along, in between points interpolated.
    fn value(&self, values: &[f32], s: f32) -> f32 {
        let f = (s - self.first) / self.step;
        let i = f.floor();
        let (a, b) = (self.index(i as isize), self.index(i as isize + 1));
        let t = if a == b { 0.0 } else { f - i };
        values[a] + (values[b] - values[a]) * t
    }

    /// The road's width `s` metres along (m).
    pub fn width(&self, s: f32) -> f32 {
        self.value(&self.widths, s)
    }

    /// How far right and left (m, negative: right) the car's middle may go from the line
    /// for the houses, trees and fences from `from` to `to` metres along (the least room
    /// there), never shutting the line itself.
    fn clear_between(&self, from: f32, to: f32) -> (f32, f32) {
        let (first, last) = (
            ((from - self.first) / self.step).floor() as isize,
            ((to - self.first) / self.step).ceil() as isize,
        );
        (first..=last)
            .map(|i| self.clear[self.index(i)])
            .fold((f32::NEG_INFINITY, f32::INFINITY), |(r, l), (a, b)| {
                (r.max(a.min(0.0)), l.min(b.max(0.0)))
            })
    }

    /// How far right and left of the line the road's edges are `s` metres along (m,
    /// negative: right).
    fn edges_at(&self, s: f32) -> (f32, f32) {
        let f = (s - self.first) / self.step;
        let i = f.floor();
        let (a, b) = (self.index(i as isize), self.index(i as isize + 1));
        let t = if a == b { 0.0 } else { f - i };
        let (ea, eb) = (self.edges[a], self.edges[b]);
        (ea.0 + (eb.0 - ea.0) * t, ea.1 + (eb.1 - ea.1) * t)
    }

    /// How far right and left of the line the ground a car can drive on goes `s` metres
    /// along (m, negative: right).
    #[cfg(test)]
    fn ground_at(&self, s: f32) -> (f32, f32) {
        let f = (s - self.first) / self.step;
        let i = f.floor();
        let (a, b) = (self.index(i as isize), self.index(i as isize + 1));
        let t = if a == b { 0.0 } else { f - i };
        let (ga, gb) = (self.ground[a], self.ground[b]);
        (ga.0 + (gb.0 - ga.0) * t, ga.1 + (gb.1 - ga.1) * t)
    }

    /// How far on it goes from `s` metres along (m; a loop: for ever).
    fn left(&self, s: f32) -> f32 {
        if self.looped {
            return f32::INFINITY;
        }
        self.first + (self.points.len() - 1) as f32 * self.step - s
    }

    /// How far `b` metres along is ahead of `a` (m; round a loop the shorter way).
    fn ahead(&self, a: f32, b: f32) -> f32 {
        let d = b - a;
        if self.looped {
            (d + self.length / 2.0).rem_euclid(self.length) - self.length / 2.0
        } else {
            d
        }
    }

    /// The point of the path nearest `p` anywhere along it, counting a point whose way
    /// is against `forward` as `FACING_WEIGHT` farther (a car put down where the path
    /// passes near itself, or crosses itself, is on the way it faces).
    fn nearest_facing(&self, p: Vec2, forward: Vec2) -> (f32, f32) {
        let ds = self.step;
        let mut best = (0.0, f32::INFINITY, f32::INFINITY);
        for i in 0..self.points.len() as isize {
            let (a, b) = (self.index(i), self.index(i + 1));
            if a == b {
                continue;
            }
            let (pa, pb) = (self.points[a], self.points[b]);
            let along = pb - pa;
            let t = ((p - pa).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let distance = pa.lerp(pb, t).distance(p);
            let facing = (1.0 - along.normalize_or_zero().dot(forward)) / 2.0;
            let score = distance + FACING_WEIGHT * facing;
            if score < best.2 {
                best = (self.first + (i as f32 + t) * ds, distance, score);
            }
        }
        (best.0, best.1)
    }

    /// The point of the path nearest `p` among those from `from` to `to` metres along, as
    /// metres along, and how far `p` is from it (m).
    fn nearest(&self, p: Vec2, from: f32, to: f32) -> (f32, f32) {
        let ds = self.step;
        let (first, last) = (
            ((from - self.first) / ds).floor() as isize,
            ((to - self.first) / ds).ceil() as isize,
        );
        let mut best = (from.max(self.first), f32::INFINITY);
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
                best = (self.first + (i as f32 + t) * ds, distance);
            }
        }
        if self.looped {
            best.0 = best.0.rem_euclid(self.length);
        }
        best
    }
}

/// A sprint's run-in: the road its grid stands on, from behind the last spot to the
/// point nearest its start (in driving order, without that point), if the grid isn't on
/// the course itself and that road passes by every spot.
fn run_in(course: &Course, terrain: &Terrain) -> Vec<(Vec2, f32)> {
    let (Some(&start), Some(pole)) = (course.line.first(), course.grid.first()) else {
        return Vec::new();
    };
    // A grid on the course past its start needs none.
    if let Some((along, _, off)) = course.nearest(pole.at, 0.0, course.length())
        && along > 1.0
        && off < course.point(along).2 / 2.0 + 2.0
    {
        return Vec::new();
    }
    let spots: Vec<Vec2> = course.grid.iter().map(|spot| spot.at).collect();
    let behind = (spots.iter()).fold(0.0f32, |far, p| far.max(p.distance(pole.at)));
    let facing = pole.forward();
    // Back along the pole's road behind the grid, then on from the pole towards the start
    // as far as it comes nearest.
    let mut way = terrain.road_from(pole.at, -facing, behind + RUN_IN_BEHIND);
    way.reverse();
    let on = terrain.road_from(pole.at, facing, pole.at.distance(start) + RUN_IN_BEHIND);
    let Some(nearest) = (on.iter().enumerate())
        .min_by(|a, b| a.1.0.distance(start).total_cmp(&b.1.0.distance(start)))
        .map(|(i, _)| i)
    else {
        return Vec::new();
    };
    way.extend_from_slice(&on[..nearest]);
    let off = |way: &[(Vec2, f32)], p: Vec2| {
        (way.windows(2))
            .map(|pair| {
                let ((a, width), (b, _)) = (pair[0], pair[1]);
                crate::road_graph::segment_distance(p, a, b) - width / 2.0
            })
            .fold(f32::INFINITY, f32::min)
    };
    // (The last spots may stand round a corner too sharp to be the same road's: from there
    // along their own road to where the way so far begins.)
    for _ in 0..course.grid.len() {
        let Some(spot) = (course.grid.iter()).find(|spot| off(&way, spot.at) > ON_ROAD) else {
            break;
        };
        let Some(&(begin, _)) = way.first() else {
            return Vec::new();
        };
        let (at, facing) = (spot.at, spot.forward());
        let on = terrain.road_from(at, facing, at.distance(begin) + RUN_IN_BEHIND);
        let to = |i: usize| on[i].0.distance(begin);
        let Some(nearest) = (0..on.len()).min_by(|&a, &b| to(a).total_cmp(&to(b))) else {
            return Vec::new();
        };
        if to(nearest) > ON_ROAD {
            return Vec::new();
        }
        let mut longer = terrain.road_from(at, -facing, behind + RUN_IN_BEHIND);
        longer.reverse();
        longer.extend_from_slice(&on[..nearest]);
        longer.append(&mut way);
        way = longer;
    }
    if way.len() < 2 || spots.iter().any(|&p| off(&way, p) > ON_ROAD) {
        return Vec::new();
    }
    way
}

/// A sprint's run-out: the road on from the finish (without it), as far as it goes up to
/// `RUN_OUT` and a little; and how far on the path goes: `RUN_OUT`, or to just short of that
/// road's end or a barricade across it at the map's edge.
fn run_out(course: &Course, terrain: &Terrain) -> (Vec<(Vec2, f32)>, f32) {
    let n = course.line.len();
    if n < 2 {
        return (Vec::new(), RUN_OUT);
    }
    let end = course.line[n - 1];
    let way = course.line[n - 1] - course.line[n - 2];
    let mut road = terrain.road_from(end, way, RUN_OUT + SPACING * 2.0);
    if road.first().is_none_or(|(p, _)| p.distance(end) > ON_ROAD) {
        return (Vec::new(), RUN_OUT);
    }
    let barricades: Vec<Barrier> = (terrain.edge_barricades().into_iter())
        .filter(|b| b.at.distance(end) < RUN_OUT * 2.0)
        .collect();
    let mut open = RUN_OUT;
    let mut walked = 0.0;
    for pair in road.windows(2) {
        let (a, b) = (pair[0].0, pair[1].0);
        for barricade in &barricades {
            // (Where the road crosses its line, within its width.)
            let (from, to) = (
                (a - barricade.at).dot(barricade.out),
                (b - barricade.at).dot(barricade.out),
            );
            if from * to > 0.0 || from == to {
                continue;
            }
            let t = from / (from - to);
            if a.lerp(b, t).distance(barricade.at) < barricade.width / 2.0 {
                open = open.min((walked + t * a.distance(b) - SHORT_OF_IT).max(0.0));
            }
        }
        walked += a.distance(b);
    }
    // (To the end of a road that ends sooner: straight on there may be a house.)
    open = open.min((walked - SHORT_OF_IT).max(SHORT_OF_IT));
    road.remove(0);
    (road, open)
}

/// A path that ends at the map's edge ends this far short of the barricade there, and one
/// whose road ends that far short of its end (m, a car's middle: its nose and a little),
/// but at least as far past the finish.
const SHORT_OF_IT: f32 = 2.6;

/// A sprint's run-in reaches this far behind its grid's last spot (m).
const RUN_IN_BEHIND: f32 = 15.0;
/// The run-in and run-out start on a road within this of the course's ends (m), and the
/// run-in passes each grid spot within this beyond the road's half width.
const ON_ROAD: f32 = 3.0;

/// How far the racing line may go either way of the road's centre at each point (m, the
/// car's middle): the road's half `widths` less `half_width` (the widest car's) and
/// `LINE_MARGIN`, none where the road is narrower.
fn bounds(widths: &[f32], half_width: f32) -> Vec<f32> {
    (widths.iter())
        .map(|w| (w / 2.0 - half_width - LINE_MARGIN).max(0.0))
        .collect()
}

/// A fold is the line coming back within `FOLD_NEAR` (m) of where it was at most
/// `FOLD_MOST` (m) before, going the same way again (within `FOLD_WAY`, the cosine).
const FOLD_NEAR: f32 = 2.0;
const FOLD_MOST: f32 = 40.0;
const FOLD_WAY: f32 = 0.7;

/// A course's `line` (with the road's `widths`) without its folds, a point every metre
/// or so: where the way to a checkpoint goes on past it to a junction and comes back
/// (the roads' graph has the checkpoint's road only from there), the line runs up, back
/// and up again over the same few metres, which no car can drive. Each such stretch is
/// left out (a loop's across its start too: its line then begins a little later).
fn unfolded(line: &[Vec2], widths: &[f32], looped: bool) -> (Vec<Vec2>, Vec<f32>) {
    // A point every metre (a loop's without its last, which is its first).
    let mut points: Vec<(Vec2, f32)> = Vec::new();
    for (pair, w) in line.windows(2).zip(widths.windows(2)) {
        let pieces = pair[0].distance(pair[1]).ceil().max(1.0) as usize;
        for k in 0..pieces {
            let t = k as f32 / pieces as f32;
            points.push((pair[0].lerp(pair[1], t), w[0] + (w[1] - w[0]) * t));
        }
    }
    if !looped && let (Some(&p), Some(&w)) = (line.last(), widths.last()) {
        points.push((p, w));
    }
    let reach = FOLD_MOST as usize;
    loop {
        let n = points.len();
        if n < 4 * reach {
            break;
        }
        let at = |i: usize| points[i % n].0;
        let way = |i: usize| (at(i + 1) - at(i)).normalize_or_zero();
        // The first point the line comes back to, and the last point where it does.
        let fold = (0..n).find_map(|i| {
            let last = if looped {
                i + reach
            } else {
                (i + reach).min(n - 2)
            };
            (i + 3..=last).rev().find_map(|j| {
                let back = at(i).distance(at(j)) < FOLD_NEAR
                    && way(i).dot(way(j)) > FOLD_WAY
                    && (i + 1..j).any(|k| way(k).dot(way(i)) < -FOLD_WAY);
                back.then_some((i, j))
            })
        });
        let Some((i, j)) = fold else {
            break;
        };
        if j >= n {
            // Across a loop's start: from where it comes back to, round to where it left.
            points = points[j - n..=i].to_vec();
        } else {
            points.drain(i + 1..j);
        }
    }
    if looped && let Some(&first) = points.first() {
        points.push(first);
    }
    points.into_iter().unzip()
}

/// A course's line resampled (`resample`): the points, the road's width at each, the
/// length (a loop's lap, a sprint's from start to finish), where along it the first point
/// is (m) and the distance between points (m).
struct Sampled {
    points: Vec<Vec2>,
    road: Vec<f32>,
    length: f32,
    first: f32,
    step: f32,
}

/// `line` (with the road `widths`) resampled evenly about every `SPACING`. A loop's points
/// go round to just short of its start; a sprint's begin on its run-in (`before`, the
/// points before its start with the road's width) and go on along its run-out (`after`)
/// for `open` m, straight on where that ends sooner (neither counted in the length).
/// None if it's too short.
fn resample(
    line: &[Vec2],
    widths: &[f32],
    looped: bool,
    before: &[(Vec2, f32)],
    (after, open): (&[(Vec2, f32)], f32),
) -> Option<Sampled> {
    let length: f32 = line.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    if line.len() < 2 || length < SPACING * 4.0 {
        return None;
    }
    let n = (length / SPACING).round().max(4.0) as usize;
    let step = length / n as f32;
    // The whole line, run-in and run-out too, metres along it from the start.
    let mut whole: Vec<(Vec2, f32)> = before.to_vec();
    whole.extend(line.iter().copied().zip(widths.iter().copied()));
    whole.extend_from_slice(after);
    whole.dedup_by(|a, b| a.0.distance(b.0) < 1e-3);
    let mut at = vec![0.0];
    for pair in whole.windows(2) {
        at.push(at.last().unwrap() + pair[0].0.distance(pair[1].0));
    }
    let start = (before.iter().map(|b| b.0))
        .chain([line[0]])
        .collect::<Vec<_>>()
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .sum::<f32>();
    let (count_in, count_out) = if looped {
        (0, 0)
    } else {
        ((start / step).floor() as usize, (open / step) as usize)
    };
    let first = -(count_in as f32) * step;
    let sample = |s: f32| {
        let s = s + start;
        let last = whole.len() - 1;
        let i = at.partition_point(|&a| a <= s).clamp(1, last) - 1;
        let span = (at[i + 1] - at[i]).max(1e-6);
        // (Straight on past the end.)
        let t = ((s - at[i]) / span).max(0.0);
        let t = if i + 1 < last { t.min(1.0) } else { t };
        let ((a, wa), (b, wb)) = (whole[i], whole[i + 1]);
        (a.lerp(b, t), wa + (wb - wa) * t.min(1.0))
    };
    let count = if looped {
        n
    } else {
        count_in + n + 1 + count_out
    };
    let (points, road): (Vec<Vec2>, Vec<f32>) =
        (0..count).map(|i| sample(first + i as f32 * step)).unzip();
    Some(Sampled {
        points,
        road,
        length: step * n as f32,
        first,
        step,
    })
}

/// The racing line along the road whose `centre` line (its points evenly spaced) and
/// width at each point (`road`) these are, for cars up to `half_width` (m, half their
/// width), clear of what stands on `terrain`: offsets on the normals of a smoothed
/// reference line, solved by `least_curvature` within a room.
///
/// First the line on the road: the room is the road less the car and `LINE_MARGIN`
/// across it there (`road_room`), narrowed by the houses, trees and fences and the race's
/// `barriers` (`clear`) and solved again. Then, if it `cuts` (else it stays on the road),
/// lines that also use the ground beside the road (`verge::beside`): one on the
/// inside of bends only (`insides`), then one either side, each clear of what stands
/// there and of the barriers, with the bending put where the grip is (`settle`). Each
/// stretch where such a line differs from the one so far is driven on the one a
/// reference car is quicker on (`quicker`), and the whole is solved once more.
///
/// A line may be `bound` at its ends (`Bound`): its first points where they are already.
fn racing_line(
    (centre, road): (&[Vec2], &[f32]),
    half_width: f32,
    looped: bool,
    terrain: &Terrain,
    barriers: &Obstacles,
    cuts: bool,
    bound: &Bound,
) -> Line {
    let n = centre.len();
    let bounds = bounds(road, half_width);
    // (On the centre line's own normals the room across a sharp corner is too little: they
    // fan out at its point.)
    let mut reference = smooth(centre, &bounds, looped);
    bound.bend(&mut reference);
    let normals = normals(&reference, looped);
    let even: Vec<(f32, f32)> = bounds.iter().map(|&b| (b, b)).collect();
    let mut room = road_room(&reference, &normals, centre, &even, looped);
    bound.hold(&mut room, &[]);
    let mut offsets = vec![0.0; n];
    let flat = vec![1.0; n];
    let solve = |room: &[(f32, f32)], sweeps: usize, offsets: &mut [f32]| {
        least_curvature(&reference, &normals, room, &flat, looped, sweeps, offsets)
    };
    solve(&room, LINE_SWEEPS, &mut offsets);
    let wide: Vec<(f32, f32)> = bounds
        .iter()
        .map(|b| b + LINE_MARGIN - WIDE_MARGIN)
        .map(|b| (b, b))
        .collect();
    let wide = road_room(&reference, &normals, centre, &wide, looped);
    let mut walls = vec![(f32::NEG_INFINITY, f32::INFINITY); n];
    let heights = levels(&reference, looped, terrain, bound.level);
    let lines = (&reference[..], &normals[..]);
    let walled = (&reference[..], &normals[..], &heights[..]);
    let on_road = (KEEP_OFF, barriers);
    let narrowed = clear(
        &mut room, &mut walls, &wide, &offsets, walled, terrain, on_road,
    );
    let gaps = bound.gaps(&walls);
    bound.hold(&mut room, &gaps);
    if narrowed {
        solve(&room, LINE_SWEEPS, &mut offsets);
    }

    let place = |offsets: &[f32]| -> Vec<Vec2> {
        (reference.iter().zip(&normals).zip(offsets))
            .map(|((c, n), d)| c + n * d)
            .collect()
    };
    // Over the ground beside the road, where it's slow (at speed a wheel on the grass
    // turns the car round: all of the verge where the reference car on the road's line
    // is slower than the first of `CUT_SPEEDS`, none from the second): inside the bends,
    // then either side of it.
    let mut timed = cuts.then(|| Timed::of(&place(&offsets), looped, bound.rolling, terrain));
    let slow: Vec<f32> = match &timed {
        Some(timed) => (timed.speeds.iter())
            .map(|v| ((CUT_SPEEDS.1 - v) / (CUT_SPEEDS.1 - CUT_SPEEDS.0)).clamp(0.0, 1.0))
            .collect(),
        None => vec![0.0; n],
    };
    let wanted: Vec<bool> = slow.iter().map(|&slow| slow > 0.0).collect();
    let across = self::normals(centre, looped);
    let mut verges = verge::beside(centre, &across, road, &wanted, looped, terrain);
    for i in 0..n {
        verges.right[i] *= slow[i];
        verges.left[i] *= slow[i];
    }
    let insides = insides(&reference, looped);
    let bend = curvatures(&reference, looped);
    let halves: Vec<(f32, f32)> = road.iter().map(|w| (w / 2.0, w / 2.0)).collect();
    let finish = |offsets: &[f32], walls: &[(f32, f32)]| {
        let edges = road_room(&reference, &normals, centre, &halves, looped);
        let ground: Vec<(f32, f32)> = (0..n)
            .map(|i| (halves[i].0 + verges.right[i], halves[i].1 + verges.left[i]))
            .collect();
        let ground = road_room(&reference, &normals, centre, &ground, looped);
        let relative = |limits: &[(f32, f32)]| {
            (limits.iter().zip(offsets))
                .map(|(&(least, most), d)| (least - d, most - d))
                .collect()
        };
        Line {
            points: place(offsets),
            walls: relative(walls),
            edges: relative(&edges),
            ground: relative(&ground),
            verges: (verges.right.iter().copied())
                .zip(verges.left.iter().copied())
                .collect(),
        }
    };
    let Some(mut timed) = timed.take() else {
        return finish(&offsets, &walls);
    };
    // The points within `NEAR_A_CUT` of one of `those`: only they are solved again.
    let near = |those: &[bool]| -> Vec<bool> {
        let mut near = vec![false; n];
        for i in (0..n as isize).filter(|&i| those[i as usize]) {
            for j in i - NEAR_A_CUT..=i + NEAR_A_CUT {
                if looped || (0..n as isize).contains(&j) {
                    near[j.rem_euclid(n as isize) as usize] = true;
                }
            }
        }
        near
    };
    let mut cut_anywhere = vec![false; n];
    let mut tried = even;
    for both in [false, true] {
        let side = |i: usize, verge: f32, inside: bool| {
            if (inside || both) && verge > 0.0 {
                (road[i] / 2.0 - half_width - LINE_MARGIN + verge).max(bounds[i])
            } else {
                bounds[i]
            }
        };
        let sides: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                (
                    side(i, verges.right[i], insides[i] < 0.0),
                    side(i, verges.left[i], insides[i] > 0.0),
                )
            })
            .collect();
        let wider: Vec<bool> = (sides.iter().zip(&tried)).map(|(a, b)| a != b).collect();
        if !wider.contains(&true) {
            continue;
        }
        let mut cut_room = road_room(&reference, &normals, centre, &sides, looped);
        tried = sides;
        // (No farther in than the reference line's bend has room for: the normals meet
        // at its middle.)
        for (i, limits) in cut_room.iter_mut().enumerate() {
            let most = FOLD / bend[i].abs().max(1e-6);
            if bend[i] > 0.0 {
                limits.1 = limits.1.min(most.max(room[i].1)).max(limits.0);
            } else {
                limits.0 = limits.0.max(-most.max(-room[i].0)).min(limits.1);
            }
        }
        let mut cut_walls = vec![(f32::NEG_INFINITY, f32::INFINITY); n];
        clear(
            &mut cut_room,
            &mut cut_walls,
            &wide,
            &offsets,
            walled,
            terrain,
            (KEEP_OFF + VERGE_KEEP_OFF, barriers),
        );
        // (Never less room than it has already; and far from any wider room, the line
        // stays as it is.)
        let near = near(&wider);
        // (On the way at will not where it's past something the other way: the room of both
        // would have that in its middle.)
        for i in 0..n {
            let apart = cut_room[i].1 < room[i].0 || cut_room[i].0 > room[i].1;
            cut_room[i] = if bound.rolling && apart {
                room[i]
            } else if near[i] {
                (cut_room[i].0.min(room[i].0), cut_room[i].1.max(room[i].1))
            } else {
                (offsets[i], offsets[i])
            };
        }
        bound.hold(&mut cut_room, &gaps);
        let mut cut_offsets = offsets.clone();
        settle(
            lines,
            &cut_room,
            looped,
            terrain,
            CUT_SWEEPS,
            &mut cut_offsets,
        );
        let cut_timed = Timed::of(&place(&cut_offsets), looped, bound.rolling, terrain);
        let cuts = quicker((&timed, &offsets), (&cut_timed, &cut_offsets), looped);
        if !cuts.contains(&true) {
            continue;
        }
        for i in 0..n {
            if cuts[i] {
                (room[i], offsets[i]) = (cut_room[i], cut_offsets[i]);
                cut_anywhere[i] = true;
            }
        }
        if !both {
            timed = Timed::of(&place(&offsets), looped, bound.rolling, terrain);
        }
    }
    if cut_anywhere.contains(&true) {
        let near = near(&cut_anywhere);
        for i in 0..n {
            if !near[i] {
                room[i] = (offsets[i], offsets[i]);
            }
        }
        settle(lines, &room, looped, terrain, CUT_SWEEPS, &mut offsets);
    }
    finish(&offsets, &walls)
}

/// What a line is bound to at its ends (a race's to nothing).
#[derive(Default)]
struct Bound<'a> {
    /// Its first points: where they are, whatever the road does there (driven already, or
    /// about to be).
    held: &'a [Vec2],
    /// Where it ends, beside the road's middle.
    end: Option<Vec2>,
    /// It's reached at speed (`Path::rolling`).
    rolling: bool,
    /// How high its road is at its first point (m), where that's known: else it begins on the
    /// lowest surface there.
    level: Option<f32>,
}

/// A bound line comes from its held points to the road's own over this many points, and
/// likewise to its end.
const BLEND: usize = 15;

impl Bound<'_> {
    /// The `reference` line through the held points and to the end.
    fn bend(&self, reference: &mut [Vec2]) {
        let n = reference.len();
        let share = |k: usize| {
            let t = (1.0 - k as f32 / BLEND as f32).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        if let Some(end) = self.end {
            let off = end - reference[n - 1];
            for k in 0..BLEND.min(n) {
                reference[n - 1 - k] += off * share(k);
            }
        }
        let held = self.held.len().min(n);
        if let Some(last) = held.checked_sub(1) {
            let off = self.held[last] - reference[last];
            for k in 1..BLEND.min(n - last) {
                reference[last + k] += off * share(k);
            }
            reference[..held].copy_from_slice(&self.held[..held]);
        }
    }

    /// Where a line driven on roads of any width passes between `walls` that shut it from both
    /// sides (a gate, a narrow bridge's railings), and `GAP` points either side of there: the
    /// middle between them, where it goes through straight.
    fn gaps(&self, walls: &[(f32, f32)]) -> Vec<Option<f32>> {
        const GAP: usize = 2;
        if !self.rolling {
            return Vec::new();
        }
        let gap = |&(right, left): &(f32, f32)| {
            let shut = right.is_finite() && left.is_finite() && right + 0.3 > left;
            shut.then_some((right + left) / 2.0)
        };
        (0..walls.len())
            .map(|i| {
                (0..=GAP).find_map(|k| {
                    let before = i.checked_sub(k).and_then(|j| gap(&walls[j]));
                    before.or_else(|| walls.get(i + k).and_then(gap))
                })
            })
            .collect()
    }

    /// No room for the held points, nor in the `gaps`.
    fn hold(&self, room: &mut [(f32, f32)], gaps: &[Option<f32>]) {
        for (room, gap) in room.iter_mut().zip(gaps) {
            if let Some(middle) = *gap {
                *room = (middle - 0.1, middle + 0.1);
            }
        }
        let held = self.held.len().min(room.len());
        room[..held].fill((0.0, 0.0));
    }
}

/// Each try of a line over the verges solves only the points within this many of one
/// with more room than before, and the last solve only those this near a cut.
const NEAR_A_CUT: isize = 40;

/// A racing line (`racing_line`): its points, and how far right and left of each (m,
/// negative: right) the houses, trees and fences leave room for the widest car's middle,
/// where the road's edges are and where the ground a car can drive on ends.
struct Line {
    points: Vec<Vec2>,
    walls: Vec<(f32, f32)>,
    edges: Vec<(f32, f32)>,
    ground: Vec<(f32, f32)>,
    /// How far past the road's edge right and left the line may use the ground (m).
    verges: Vec<(f32, f32)>,
}

/// Sweeps of each solve of a line over the verges (from the line before it).
const CUT_SWEEPS: usize = 200;
/// The line uses the verges where the reference car on the road's line is slower than
/// the first of these (m/s), less and less of them up to the second.
const CUT_SPEEDS: (f32, f32) = (14.0, 20.0);
/// A cut goes no farther in than this share of the reference line's radius there.
const FOLD: f32 = 0.7;
/// The inside of a bend, for cutting it: the side the reference line's sharpest bend
/// within this many points turns to, if that's tighter than `INSIDE_BEND` (1/m).
const INSIDE_NEAR: isize = 10;
const INSIDE_BEND: f32 = 1.0 / 80.0;

/// Which side of each of `reference`'s points is the inside of the bend near it: left
/// (1), right (−1), or neither (0, on a straight).
fn insides(reference: &[Vec2], looped: bool) -> Vec<f32> {
    let bend = curvatures(reference, looped);
    let n = bend.len() as isize;
    (0..n)
        .map(|i| {
            let sharpest = (i - INSIDE_NEAR..=i + INSIDE_NEAR)
                .filter(|&j| looped || (0..n).contains(&j))
                .map(|j| bend[j.rem_euclid(n) as usize])
                .fold(
                    0.0f32,
                    |most, k| if k.abs() > most.abs() { k } else { most },
                );
            if sharpest.abs() > INSIDE_BEND {
                sharpest.signum()
            } else {
                0.0
            }
        })
        .collect()
}

/// The solve is done in this many rounds, the grip under the line looked up anew for
/// each.
const SETTLE_ROUNDS: usize = 2;

/// `least_curvature` on the ground as it is: a bend counts by the grip under it squared
/// (`Going::hold`: the speed through a bend goes by the bend over the grip), so the line
/// bends on the road and runs straighter over the grass. `sweeps` in all, in
/// `SETTLE_ROUNDS` rounds: the grip is looked up where the line was the round before.
fn settle(
    (reference, normals): (&[Vec2], &[Vec2]),
    room: &[(f32, f32)],
    looped: bool,
    terrain: &Terrain,
    sweeps: usize,
    offsets: &mut [f32],
) {
    let mut weights: Vec<f32> = Vec::new();
    for round in 0..SETTLE_ROUNDS {
        let points: Vec<Vec2> = (reference.iter().zip(normals).zip(offsets.iter()))
            .map(|((c, n), d)| c + n * d)
            .collect();
        let hold = Going::of(&points, looped, terrain).hold;
        let now = hold.iter().map(|h| 1.0 / (h * h).max(0.05));
        weights = if round == 0 {
            now.collect()
        } else {
            (now.zip(&weights))
                .map(|(now, was)| (now + was) / 2.0)
                .collect()
        };
        least_curvature(
            reference,
            normals,
            room,
            &weights,
            looped,
            sweeps / SETTLE_ROUNDS,
            offsets,
        );
    }
}

/// The car the two lines are compared for (`quicker`): what its tires do (m/s²) and its
/// engine's power for its weight (W/kg), about the catalogue's middle.
const REFERENCE: Grip = Grip {
    lateral: 7.5,
    braking: 6.7,
    accel: 4.5,
};
const REFERENCE_POWER: f32 = 70.0;
/// The lines differ where their offsets are this far apart (m) or the reference car's
/// speeds on them (m/s); a stretch of that is cut if the cut saves this long (s) and
/// this share of the stretch's time.
const DIFFERENT: (f32, f32) = (0.2, 0.3);
const SAVED: (f32, f32) = (0.05, 0.02);

/// A line as the reference car drives it (`REFERENCE`): its speed at each point (m/s)
/// and the time from each to the next (s).
struct Timed {
    speeds: Vec<f32>,
    times: Vec<f32>,
}

impl Timed {
    fn of(points: &[Vec2], looped: bool, rolling: bool, terrain: &Terrain) -> Self {
        let n = points.len();
        let going = Going::of(points, looped, terrain);
        let curvature = curvatures(points, looped);
        let ends = (looped, rolling);
        let speeds = speeds(&curvature, &going, ends, REFERENCE, REFERENCE_POWER);
        let times = (0..n)
            .map(|i| {
                let next = if looped {
                    (i + 1) % n
                } else {
                    (i + 1).min(n - 1)
                };
                going.gaps[i] / ((speeds[i] + speeds[next]) / 2.0).max(1.0)
            })
            .collect();
        Self { speeds, times }
    }
}

/// Where the cut line (as the reference car drives it, and its offsets: `cut`) is to be
/// driven rather than the line so far (`road`): per point, whole stretches where the two
/// differ at a time, those the reference car is quicker over on the cut line.
fn quicker(road: (&Timed, &[f32]), cut: (&Timed, &[f32]), looped: bool) -> Vec<bool> {
    let n = road.1.len();
    let ((road_speeds, road_times), (cut_speeds, cut_times)) = (
        (&road.0.speeds, &road.0.times),
        (&cut.0.speeds, &cut.0.times),
    );
    let differs: Vec<bool> = (0..n)
        .map(|i| {
            (road.1[i] - cut.1[i]).abs() > DIFFERENT.0
                || (road_speeds[i] - cut_speeds[i]).abs() > DIFFERENT.1
        })
        .collect();
    let mut cuts = vec![false; n];
    // From a point where they don't differ (round a loop), stretch by stretch.
    let Some(start) = differs.iter().position(|d| !d) else {
        let (a, b): (f32, f32) = (road_times.iter().sum(), cut_times.iter().sum());
        return vec![b < a - SAVED.0.max(SAVED.1 * a); n];
    };
    let order: Vec<usize> = if looped {
        (0..n).map(|k| (start + k) % n).collect()
    } else {
        (0..n).collect()
    };
    let mut k = 0;
    while k < n {
        if !differs[order[k]] {
            k += 1;
            continue;
        }
        let from = k;
        while k < n && differs[order[k]] {
            k += 1;
        }
        let stretch = &order[from..k];
        let time = |times: &[f32]| stretch.iter().map(|&i| times[i]).sum::<f32>();
        let (a, b) = (time(road_times), time(cut_times));
        if b < a - SAVED.0.max(SAVED.1 * a) {
            for &i in stretch {
                cuts[i] = true;
            }
        }
    }
    cuts
}

/// What the ground is like under a line, at each of its points: how far it is to the
/// next (m), the share of the grip on dry asphalt the ground there gives (`hold`: the
/// middle of what the wheels either side stand on), how much its soft ground slows a
/// car beyond asphalt's (`drag`, m/s²), and the most speed its humps and hollows allow
/// off the road (`most`, m/s; infinite on it).
#[derive(Clone, Debug)]
pub struct Going {
    pub gaps: Vec<f32>,
    pub hold: Vec<f32>,
    pub drag: Vec<f32>,
    pub most: Vec<f32>,
    /// Downhill, what the hill takes from the brakes (m/s²): counted on the lines of `roam`, over
    /// the steepest tracks there are.
    fall: Vec<f32>,
}

/// The wheels are looked for this far either side of the line (m).
const TRACK: f32 = 0.7;
/// Off the road, over a hump or through a hollow, no faster than this much up or down
/// takes (m/s²).
const HEAVE: f32 = 3.0;

impl Going {
    /// Asphalt, `n` points `gap` apart.
    fn even(n: usize, gap: f32) -> Self {
        Self {
            gaps: vec![gap; n],
            hold: vec![1.0; n],
            drag: vec![0.0; n],
            most: vec![f32::INFINITY; n],
            fall: vec![0.0; n],
        }
    }

    /// Along `points` on `terrain`.
    fn of(points: &[Vec2], looped: bool, terrain: &Terrain) -> Self {
        let n = points.len();
        let at = |i: isize| {
            if looped {
                i.rem_euclid(n as isize) as usize
            } else {
                i.clamp(0, n as isize - 1) as usize
            }
        };
        let mut going = Self::even(n, SPACING);
        let mut heights = vec![0.0; n];
        let mut off = vec![false; n];
        let mut level = f32::NEG_INFINITY;
        for i in 0..n {
            let (before, after) = (points[at(i as isize - 1)], points[at(i as isize + 1)]);
            going.gaps[i] = points[i].distance(after).max(1e-3);
            let way = (after - before).normalize_or(Vec2::NEG_Y);
            let side = Vec2::new(way.y, -way.x) * TRACK;
            let wheels =
                [points[i] - side, points[i] + side].map(|p| terrain.ground(p.x, p.y, level + 0.5));
            level = (wheels[0].height + wheels[1].height) / 2.0;
            heights[i] = level;
            let mean =
                |of: fn(Surface) -> f32| (of(wheels[0].surface) + of(wheels[1].surface)) / 2.0;
            going.hold[i] = mean(Surface::grip);
            going.drag[i] = crate::physics::tire::ROLLING * G * (mean(Surface::rolling) - 1.0);
            off[i] = wheels.iter().any(|ground| !paved(ground.surface));
        }
        for i in 0..n {
            const EITHER: isize = 3;
            let (a, b) = (at(i as isize - EITHER), at(i as isize + EITHER));
            let far = 2.0 * EITHER as f32 * going.gaps[i];
            going.fall[i] = (G * (heights[a] - heights[b]) / far).clamp(0.0, 0.3 * G);
        }
        for i in 0..n {
            let (a, b) = (at(i as isize - 1), at(i as isize + 1));
            if !off[i] || a == i || b == i {
                continue;
            }
            let gap = (going.gaps[a] + going.gaps[i]) / 2.0;
            let heave = (heights[a] - 2.0 * heights[i] + heights[b]).abs() / (gap * gap);
            going.most[i] = (HEAVE / heave.max(1e-6)).sqrt();
        }
        going
    }
}

/// Whether `surface` is a road's (or a track's).
fn paved(surface: Surface) -> bool {
    matches!(
        surface,
        Surface::Asphalt | Surface::Cobbles | Surface::Gravel | Surface::Dirt
    )
}

/// By a house reaching into the road, the line's margin may shrink to this (m).
const WIDE_MARGIN: f32 = 0.0;

/// Passes of a plain smoothing over the centre line, for the reference line.
const SMOOTHING: usize = 100;

/// `points` smoothed (the corners of the road's line rounded off), each kept within its
/// `bounds` of where it was.
fn smooth(points: &[Vec2], bounds: &[f32], looped: bool) -> Vec<Vec2> {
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
            next[i] = points[i] + (p - points[i]).clamp_length_max(bounds[i]);
        }
        std::mem::swap(&mut smoothed, &mut next);
    }
    smoothed
}

/// The centre line's segments either way of a point that its room is measured against.
const ROOM_SEGMENTS: isize = 6;

/// How far along each of the `normals` from the `reference` line's points (the least and
/// the most, m) the car's middle stays within its room about the road's `centre` line
/// (its segments near the point): `sides` is how far right and left of the centre line
/// that room goes at each of its points (m). The stretch of it through the point (or the
/// nearest).
fn road_room(
    reference: &[Vec2],
    normals: &[Vec2],
    centre: &[Vec2],
    sides: &[(f32, f32)],
    looped: bool,
) -> Vec<(f32, f32)> {
    let n = centre.len() as isize;
    let mut spans: Vec<(f32, f32)> = Vec::new();
    (0..n)
        .map(|i| {
            let (c, normal) = (reference[i as usize], normals[i as usize]);
            let (right, left) = sides[i as usize];
            let bound = right.min(left);
            spans.clear();
            for j in i - ROOM_SEGMENTS..i + ROOM_SEGMENTS {
                if !looped && (j < 0 || j + 1 >= n) {
                    continue;
                }
                let (ja, jb) = (j.rem_euclid(n) as usize, (j + 1).rem_euclid(n) as usize);
                let (a, b) = (centre[ja], centre[jb]);
                let axis = (b - a).normalize_or(Vec2::X);
                let along = Vec2::new(a.distance(b) / 2.0, 0.0);
                // Within the lesser side's room of the segment all round...
                let segment = ((a + b) / 2.0, axis, along);
                spans.extend(through(segment, bound.max(1e-3), c, normal));
                // ... and where a side has more (a verge), as far as the segment's own
                // points have: across it, and round its first point.
                let (sa, sb) = (sides[ja], sides[jb]);
                let (right, left) = (sa.0.min(sb.0), sa.1.min(sb.1));
                if right.max(left) > bound + 1e-3 {
                    let to_left = Vec2::new(axis.y, -axis.x);
                    let middle = (a + b) / 2.0 + to_left * (left - right) / 2.0;
                    let across = along + Vec2::new(0.0, (left + right) / 2.0);
                    spans.extend(through((middle, axis, across), 1e-3, c, normal));
                }
                if sa.0.max(sa.1) > bound + 1e-3 {
                    let to_left = Vec2::new(axis.y, -axis.x);
                    let middle = a + to_left * (sa.1 - sa.0) / 2.0;
                    let round = (sa.0 + sa.1) / 2.0;
                    spans.extend(through((middle, axis, Vec2::ZERO), round, c, normal));
                }
            }
            if spans.is_empty() {
                return (0.0, 0.0);
            }
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            // The stretches the spans make up; the one through the point, or the nearest.
            let mut best = (f32::INFINITY, (0.0, 0.0));
            let mut stretch = spans[0];
            for &span in spans[1..].iter().chain([&(f32::INFINITY, f32::INFINITY)]) {
                if span.0 <= stretch.1 {
                    stretch.1 = stretch.1.max(span.1);
                    continue;
                }
                let off = if stretch.0 <= 0.0 && stretch.1 >= 0.0 {
                    0.0
                } else {
                    stretch.0.abs().min(stretch.1.abs())
                };
                if off < best.0 {
                    best = (off, stretch);
                }
                stretch = span;
            }
            best.1
        })
        .collect()
}

/// The centre line's left at each of `centre`'s points (unit), over two points either way
/// (the road's line has kinks where it was simplified).
fn normals(centre: &[Vec2], looped: bool) -> Vec<Vec2> {
    let n = centre.len() as isize;
    let at = |i: isize| {
        if looped {
            i.rem_euclid(n) as usize
        } else {
            i.clamp(0, n - 1) as usize
        }
    };
    (0..n)
        .map(|i| {
            let way = (centre[at(i + 2)] - centre[at(i - 2)]).normalize_or(Vec2::NEG_Y);
            Vec2::new(way.y, -way.x)
        })
        .collect()
}

/// The line of least curvature along `centre`: each point moved sideways by its
/// `offsets` (m, on the centre line's `normals`), each within its `room` (the least and
/// the most, m), so that the sum of the squared curvatures at the points, each counted
/// `weights` times, is least (the curvature as the second difference of the points, for
/// the distances between them as they are when called). `sweeps` of Gauss–Seidel
/// (over-relaxed) on `offsets` as they are, each clamped into its room after its update;
/// a loop wraps round, a sprint's ends stay where they are.
fn least_curvature(
    centre: &[Vec2],
    normals: &[Vec2],
    room: &[(f32, f32)],
    weights: &[f32],
    looped: bool,
    sweeps: usize,
    offsets: &mut [f32],
) {
    let n = centre.len();
    if n < 5 {
        return;
    }
    let at = |i: isize| {
        if looped {
            i.rem_euclid(n as isize) as usize
        } else {
            i.clamp(0, n as isize - 1) as usize
        }
    };
    let mut points: Vec<Vec2> = (0..n)
        .map(|i| centre[i] + normals[i] * offsets[i])
        .collect();
    // The second difference at `j` is `before × p[j-1] - (before + after) × p[j] + after ×
    // p[j+1]`, counted `count` times (its weight and the length it stands for): none at a
    // sprint's ends.
    let gaps: Vec<f32> = (0..n)
        .map(|i| points[i].distance(points[at(i as isize + 1)]))
        .collect();
    let least = gaps.iter().sum::<f32>() / n as f32 * LEAST_GAP;
    let terms: Vec<Option<(f32, f32, f32)>> = (0..n)
        .map(|j| {
            if !looped && (j < 1 || j > n - 2) {
                return None;
            }
            let (h0, h1) = (gaps[at(j as isize - 1)].max(least), gaps[j].max(least));
            let (before, after) = (2.0 / (h0 * (h0 + h1)), 2.0 / (h1 * (h0 + h1)));
            Some((before, after, weights[j] * (h0 + h1) / 2.0))
        })
        .collect();
    let (first, last) = if looped { (0, n) } else { (1, n - 1) };
    for _ in 0..sweeps {
        for i in first..last {
            // (No room: where it is.)
            let (least, most) = room[i];
            if most <= least {
                let d = offsets[i].clamp(least, least);
                if d != offsets[i] {
                    offsets[i] = d;
                    points[i] = centre[i] + normals[i] * d;
                }
                continue;
            }
            let normal = normals[i];
            let (mut pull, mut weight) = (0.0, 0.0);
            for (k, j) in [at(i as isize - 1), i, at(i as isize + 1)]
                .into_iter()
                .enumerate()
            {
                let Some((before, after, count)) = terms[j] else {
                    continue;
                };
                // (At a sprint's ends but one, `at` gives the point itself for the one
                // beyond: it has no term.)
                if k != 1 && j == i {
                    continue;
                }
                let second = points[at(j as isize - 1)] * before - points[j] * (before + after)
                    + points[at(j as isize + 1)] * after;
                // How the point comes into the second difference at `j`.
                let c = [after, -(before + after), before][k];
                pull += count * c * normal.dot(second);
                weight += count * c * c;
            }
            if weight <= 0.0 {
                continue;
            }
            let d = (offsets[i] - LINE_RELAX * pull / weight).clamp(least, most.max(least));
            offsets[i] = d;
            points[i] = centre[i] + normal * d;
        }
    }
}

/// Points nearer each other than this share of the mean distance count as that far apart
/// in `least_curvature` (bunched on the inside of a tight bend).
const LEAST_GAP: f32 = 0.3;

/// How far the line keeps from what stands by the road (m, the car's middle), and how
/// much farther than the line's room it looks for it (m).
const KEEP_OFF: f32 = 1.8;
const KEEP_OFF_REACH: f32 = 3.0;
/// With room on the verges the line keeps this much farther from what stands there (m):
/// through a quick S-bend the cars are up to a metre off the line.
const VERGE_KEEP_OFF: f32 = 0.7;

/// The road's height at each of `points` along it, followed from the lowest surface at the
/// first, or the one at `from` (round a loop once before, so its start is followed too): a bridge over the road
/// is above it, a bridge the road takes under it.
fn levels(points: &[Vec2], looped: bool, terrain: &Terrain, from: Option<f32>) -> Vec<f32> {
    let mut level = from.unwrap_or(f32::NEG_INFINITY);
    let mut at = |p: &Vec2| {
        level = terrain.ground(p.x, p.y, level + 0.5).height;
        level
    };
    if looped {
        points.iter().for_each(|p| {
            at(p);
        });
    }
    points.iter().map(at).collect()
}

/// The line's `room` at each point (the least and most offset on `normals` from `centre`)
/// narrowed so its middle keeps `keep_off` from the houses, trees and fences on `terrain`
/// at the road's height there (`heights`; not a bridge's railings over it): each one shuts the offsets that come nearer it, and the line
/// keeps to the side of it with room, the side the line is on (`offsets`) if it can.
/// Where one leaves no room either side (a house's corner in the road), the line may use
/// the `wide` room (the road less the car's half width alone). `walls` (from no limits)
/// get the limits the houses, trees and fences alone set, those beyond the room too.
/// A race's `barriers` count like them. Whether any room was narrowed.
/// (`walls` are right only for the `keep_off` the brain counts on, `KEEP_OFF`.)
fn clear(
    room: &mut [(f32, f32)],
    walls: &mut [(f32, f32)],
    wide: &[(f32, f32)],
    offsets: &[f32],
    (centre, normals, heights): (&[Vec2], &[Vec2], &[f32]),
    terrain: &Terrain,
    (keep_off, barriers): (f32, &Obstacles),
) -> bool {
    let mut narrowed = false;
    for (i, (&c, &normal)) in centre.iter().zip(normals).enumerate() {
        let (mut least, mut most) = room[i];
        let height = heights[i];
        let reach = least.abs().max(most.abs()) + keep_off + KEEP_OFF_REACH;
        for o in (terrain.obstacles.near(c, reach)).chain(barriers.near(c, reach)) {
            if !(o.bottom < height + 1.5 && o.top > height + 0.3) {
                continue;
            }
            // (Also halfway to the points either side: a house's corner could reach in
            // between them.)
            let shape = (o.center, Vec2::from_angle(o.angle), o.half);
            let way = Vec2::new(-normal.y, normal.x) * SPACING / 2.0;
            let Some((a, b)) = ([c - way, c, c + way].into_iter())
                .filter_map(|c| through(shape, keep_off, c, normal))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            else {
                continue;
            };
            let wall = &mut walls[i];
            if b <= least {
                wall.0 = wall.0.max(b);
                continue;
            }
            if a >= most {
                wall.1 = wall.1.min(a);
                continue;
            }
            // Its side with room, the line's own if both have.
            let (below, above) = (a - least, most - b);
            let d = offsets[i];
            narrowed = true;
            let keep_below = match (below > 0.0, above > 0.0) {
                (true, true) => (d - a).abs() < (d - b).abs() || d <= a,
                (true, false) => true,
                (false, true) => false,
                (false, false) => {
                    // No room either side (a house reaching into the road): into the
                    // margin on its far side, as far as it makes room.
                    let (wide_below, wide_above) = (a - wide[i].0, wide[i].1 - b);
                    if wide_above >= wide_below {
                        least = b.min(wide[i].1);
                        most = most.max(least);
                        wall.0 = wall.0.max(b);
                    } else {
                        most = a.max(wide[i].0);
                        least = least.min(most);
                        wall.1 = wall.1.min(a);
                    }
                    continue;
                }
            };
            if keep_below {
                most = most.min(a).max(least);
                wall.1 = wall.1.min(a);
            } else {
                least = least.max(b).min(most);
                wall.0 = wall.0.max(b);
            }
        }
        room[i] = (least, most);
    }
    narrowed
}

/// The offsets `d` (m along `normal` from `c`) at which a point `c + normal × d` comes
/// nearer than `reach` to a box (its middle, `half` its size along its `axis` (unit) and
/// across): from where to where, if it does anywhere.
fn through(
    (center, axis, half): (Vec2, Vec2, Vec2),
    reach: f32,
    c: Vec2,
    normal: Vec2,
) -> Option<(f32, f32)> {
    let across = Vec2::new(-axis.y, axis.x);
    // In the box's frame: the line through `p` going `v`.
    let (p, v) = {
        let rel = c - center;
        (
            Vec2::new(rel.dot(axis), rel.dot(across)),
            Vec2::new(normal.dot(axis), normal.dot(across)),
        )
    };
    // Where it's within `half` of the middle on both axes.
    let slab = |half: Vec2| {
        let mut span = (f32::NEG_INFINITY, f32::INFINITY);
        for k in 0..2 {
            let (p, v, h) = (p[k], v[k], half[k]);
            if v.abs() < 1e-6 {
                if p.abs() > h {
                    return None;
                }
            } else {
                let (t1, t2) = ((-h - p) / v, (h - p) / v);
                span = (span.0.max(t1.min(t2)), span.1.min(t1.max(t2)));
            }
        }
        (span.0 < span.1).then_some(span)
    };
    // Where it's within `reach` of `corner`.
    let disc = |corner: Vec2| {
        let rel = p - corner;
        let (b, cc) = (rel.dot(v), rel.length_squared() - reach * reach);
        let root = b * b - cc;
        (root > 0.0).then(|| (-b - root.sqrt(), -b + root.sqrt()))
    };
    // The box grown by `reach`, round at the corners: two crossed slabs and four discs;
    // it's convex, so the line's way through it is one span.
    let h = half;
    [
        slab(h + Vec2::new(reach, 0.0)),
        slab(h + Vec2::new(0.0, reach)),
        disc(h),
        disc(-h),
        disc(Vec2::new(h.x, -h.y)),
        disc(Vec2::new(-h.x, h.y)),
    ]
    .into_iter()
    .flatten()
    .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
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

    /// On a road `wet` (0 dry, 1 soaked; see `Surface::grip_in`), the axle whose rubber
    /// keeps least of its grip there setting it.
    pub fn wet(self, setup: &CarSetup, wet: f32) -> Self {
        let kept = [true, false]
            .map(|front| Surface::Asphalt.grip_in(wet, setup.axle(front).tire.compound.wet))
            .into_iter()
            .fold(1.0, f32::min);
        Self {
            lateral: self.lateral * kept,
            braking: self.braking * kept,
            accel: self.accel * kept,
        }
    }
}

/// In a bend taking all the grip sideways, the AI still counts on this share of it for
/// braking and pulling away.
const LEFT_OVER: f32 = 0.3;

/// The speed aimed for at each point of a path (m/s), for a car with `grip`.
#[derive(Clone, Debug)]
pub struct Profile {
    pub speeds: Vec<f32>,
}

impl Profile {
    pub fn new(path: &Path, grip: Grip) -> Self {
        let speeds = speeds(
            &path.curvature,
            &path.going,
            (path.looped, path.rolling),
            grip,
            f32::INFINITY,
        );
        Self { speeds }
    }

    /// The speed aimed for `s` metres along `path`.
    pub fn at(&self, path: &Path, s: f32) -> f32 {
        path.value(&self.speeds, s)
    }
}

/// The speed at each point of a line (its `curvature` at each, the ground under it
/// `going`) for a car with `grip` on asphalt and an engine of `power` for its weight
/// (W/kg; infinite: only the tires limit pulling away): what the bend allows on the
/// ground's share of the grip (`sqrt(a_lat / k)`) and the ground's humps, then a backward
/// pass for braking and a forward one for pulling (each with what the bend leaves of the
/// grip, pulling less what soft ground takes). A line that isn't `looped` starts from
/// standing, unless it's reached `rolling`, and stops at its end.
fn speeds(
    curvature: &[f32],
    going: &Going,
    (looped, rolling): (bool, bool),
    grip: Grip,
    power: f32,
) -> Vec<f32> {
    // Of the tires' grip along the car, the share the bend at point `i` at `v` (m/s)
    // leaves (the friction circle), but never all of it.
    let left_over = |v: f32, i: usize| {
        let lateral = grip.lateral * going.hold[i];
        let sideways = (v * v * curvature[i].abs() / lateral).min(1.0);
        (1.0 - sideways * sideways).sqrt().max(LEFT_OVER)
    };
    let n = curvature.len();
    let mut speeds: Vec<f32> = (0..n)
        .map(|i| {
            (grip.lateral * going.hold[i] / curvature[i].abs().max(1e-6))
                .sqrt()
                .min(TOP_SPEED)
                .min(going.most[i])
        })
        .collect();
    if !looped {
        // Stopped at the run-out's end.
        speeds[n - 1] = 0.0;
    }
    // Braking for what's ahead: backwards, twice round a loop.
    let rounds = if looped { 2 } else { 1 };
    for k in (0..n * rounds).rev() {
        let i = k % n;
        let Some(after) = (if looped {
            Some((i + 1) % n)
        } else {
            (i + 1 < n).then_some(i + 1)
        }) else {
            continue;
        };
        let mut braking = grip.braking * going.hold[after] * left_over(speeds[after], after);
        if rolling {
            braking = (braking - going.fall[after]).max(LEAST_PULL);
        }
        let most = (maths::powi(speeds[after], 2) + 2.0 * braking * going.gaps[i]).sqrt();
        speeds[i] = speeds[i].min(most);
    }
    // Pulling away no harder than the driven wheels can (a sprint from a standstill).
    if !looped && !rolling {
        speeds[0] = speeds[0].min(3.0);
    }
    for k in 0..n * rounds {
        let i = k % n;
        let Some(before) = (if looped {
            Some((i + n - 1) % n)
        } else {
            i.checked_sub(1)
        }) else {
            continue;
        };
        let pull = (grip.accel * going.hold[before] * left_over(speeds[before], before))
            .min(power / speeds[before].max(1.0));
        let accel = (pull - going.drag[before]).max(LEAST_PULL);
        let most = (maths::powi(speeds[before], 2) + 2.0 * accel * going.gaps[before]).sqrt();
        speeds[i] = speeds[i].min(most);
    }
    speeds
}

/// On soft ground a car still gains at least this (m/s²), as the profile reckons.
const LEAST_PULL: f32 = 0.3;

/// Another car near an AI driver, as the server has it: its box's middle, how it moves,
/// which way it points (unit) and how big its box is (half its length and width, m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Other {
    pub at: Vec2,
    pub velocity: Vec2,
    pub forward: Vec2,
    pub half_length: f32,
    pub half_width: f32,
}

impl Other {
    /// A car whose body is `body`, its box `hull` (in the body's frame).
    pub fn of(body: &RigidBody, hull: &Obb) -> Self {
        let placed = hull.placed(body.position, body.rotation);
        Self {
            at: placed.center.xz(),
            velocity: body.velocity.xz(),
            forward: (body.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y),
            half_length: hull.half.z,
            half_width: hull.half.x,
        }
    }
}

/// What an AI driver knows each step besides its own car: the cars near it that it has
/// to mind (the server's: the other racers in its world, if cars collide), whether R
/// puts it back on the course (the race's resets), and whether the rescue helicopter has
/// its car; and when the coming step ends (s, the server's clock: a drag race's tree is
/// on it).
#[derive(Clone, Copy, Default)]
pub struct Sense<'a> {
    pub others: &'a [Other],
    /// The traffic by it (none with AI drivers in a race).
    pub traffic: &'a [traffic::Vehicle],
    pub resets: bool,
    pub taken: bool,
    pub now: f64,
    /// The map (the server's): a drag race's driver tries its launch on it.
    pub terrain: Option<&'a Terrain>,
}

/// The others it minds are within this far of it (m): the server's filter.
pub const SEE: f32 = 130.0;
/// A car ahead in its way within this far (m, gap) that's slower than it wants to go
/// makes it look for another way past (or follow).
const FOLLOW_RANGE: f32 = 40.0;
/// A car coming the other way in its way is one it would meet within this long (s).
const MEET_TIME: f32 = 4.0;
/// Coming the other way: faster than this towards it (m/s).
const ONCOMING: f32 = 1.0;
/// Room it keeps between its side and another car's (m), and between its side and the
/// road's edge.
const CLEARANCE: f32 = 0.6;
/// Slowly (up to `CLEARANCE_SPEED`, m/s) it squeezes by a car standing (slower than
/// `STANDING`, m/s) as near as this (m).
const CLEARANCE_SLOW: f32 = 0.25;
const CLEARANCE_SPEED: f32 = 10.0;
const STANDING: f32 = 0.5;
/// A car coming back towards it no faster than this (m/s) is gone round as one standing.
const ROLLS_BACK: f32 = 2.0;
const SIDE_MARGIN: f32 = 0.3;
/// Beside a car it would like this much more room than `CLEARANCE` (m).
const ROOM_BESIDE: f32 = 0.8;
/// Following: the gap it keeps at a standstill (m) and per m/s (s), how quickly it closes
/// a gap (m/s per m), and the share of its braking it counts on doing so.
const FOLLOW_GAP: f32 = 2.0;
const FOLLOW_TIME: f32 = 0.4;
const FOLLOW_CLOSE: f32 = 0.6;
const FOLLOW_BRAKING: f32 = 0.7;
/// The offsets from the path it weighs (evenly across the road's room), and what each
/// costs: per m/s slower than it wants (a car in the way), per m off the path, per m from
/// where it's going now, per m short of the room it likes beside a car, and through a
/// car beside it.
const OFFSETS: usize = 9;
const SLOWER_COST: f32 = 1.0;
const LINE_COST: f32 = 0.25;
const KEEP_COST: f32 = 0.3;
const BESIDE_COST: f32 = 2.0;
const THROUGH_COST: f32 = 1000.0;
/// Beside a car with no room to stay there, it drops back this much slower than it (m/s).
const DROP_BACK: f32 = 3.0;
/// Past a car slower than `CRAWL` (m/s) ahead, it may go this far past the road's edge
/// (m, its middle), at this cost per m.
const CRAWL: f32 = 5.0;
const VERGE: f32 = 1.5;
const VERGE_COST: f32 = 3.0;
/// Nearer than this to a sprint's run-out's end (m), a metre less of free road ahead at an
/// offset costs so much.
const PULLS_UP: f32 = RUN_OUT;
const PULLS_UP_COST: f32 = 2.0;
/// How far on a path goes (m), and the offsets at its end (m left, the right one first).
type End = (f32, (f32, f32));
/// How fast it moves across the road to another offset (m/s, and per m/s of speed), at
/// most.
const SIDEWAYS: (f32, f32, f32) = (1.0, 0.08, 2.5);
/// And how quickly that speed changes (m/s²).
const SIDEWAYS_ACCEL: f32 = 4.0;
/// Off the path, the corners ahead are tighter (or wider): checked at these distances
/// ahead (m).
const CORNERS_AHEAD: [f32; 4] = [0.0, 10.0, 20.0, 30.0];
/// A point of the path whose way is against the car's counts as this much farther (m),
/// finding the car's place afresh.
const FACING_WEIGHT: f32 = 10.0;

/// Stuck: slower than `STUCK_SPEED` (m/s) with the throttle on for `SLOW_TIME` (s), more
/// than the road's half width and `OFF_REACH` (m, the gates' reach) off the path for
/// `OFF_TIME` without coming `OFF_NEARER` (m) nearer, or facing over `WRONG_ANGLE` (its cosine) off the path's way for
/// `WRONG_TIME`.
const STUCK_SPEED: f32 = 1.0;
const SLOW_TIME: f32 = 3.0;
const OFF_REACH: f32 = 6.0;
const OFF_TIME: f32 = 5.0;
const OFF_NEARER: f32 = 3.0;
const WRONG_ANGLE: f32 = -0.35;
const WRONG_TIME: f32 = 3.0;
/// Not `PROGRESS` (m) on along the path in `NO_PROGRESS` (s), whatever holds it, is
/// stuck too.
const PROGRESS: f32 = 5.0;
const NO_PROGRESS: f32 = 20.0;
/// After R, the helicopter takes the car within this long (s), or it wasn't coming (still
/// flying off from the last time): it backs out instead, and doesn't press R again for
/// `NO_RESET` (s).
const RESET_WAIT: f32 = 1.0;
const NO_RESET: f32 = 10.0;
/// Backing out: this long (s; longer by `REVERSE_MORE` each time again, up to
/// `REVERSE_MOST`), at this throttle, no faster than `REVERSE_TOP` (m/s); given up after
/// `REVERSE_GIVE_UP` (s) more if reverse won't go in.
const REVERSE_TIME: f32 = 2.0;
const REVERSE_MORE: f32 = 0.5;
const REVERSE_MOST: f32 = 4.0;
const REVERSE_THROTTLE: f32 = 0.5;
const REVERSE_TOP: f32 = 4.0;
const REVERSE_GIVE_UP: f32 = 4.0;
/// Stuck off the road more than twice, it makes for a point this much farther along the
/// path each time (m), up to `DETOURS` times as far.
const DETOUR: f32 = 25.0;
const DETOURS: u32 = 4;
/// Standing this long (s) behind a car in its way, wanting to be this far (m) across from
/// where it is, it backs off this long (s) to turn out round it; standing behind one
/// `BLOCKED_WAIT` (s) whatever it wants, it backs off too.
const BLOCKED_TIME: f32 = 1.5;
const BLOCKED_WAIT: f32 = 4.0;
const BLOCKED_ASIDE: f32 = 1.0;
const BACK_OFF: f32 = 1.5;
/// Too near a standing car to swing out round it (by more than `SHORT_LEAST`, m), it backs
/// off straight as far as it takes and this much farther (m), keeping `BEHIND_GAP` (m)
/// from a car behind it; by less it swings out all the same (the arcs have room to spare).
const SHORT_LEAST: f32 = 0.3;
const SHORT_MORE: f32 = 0.5;
const BEHIND_GAP: f32 = 1.5;
/// A car in its way that's stood this long (s) is standing (not pulling away, as on the
/// grid).
const STOOD: f32 = 1.0;
/// Swinging out round a standing car: arcs this many times as wide as the lock turns, at
/// most this fast (m/s).
const SWING: f32 = 1.5;
const SWING_SPEED: f32 = 3.0;
/// Backed off from a car that waited for it, it stands this long (s), making way.
const MAKE_WAY: f32 = 4.0;
/// Driven on this long (s) without getting stuck, its tries are forgotten.
const TRIES_FORGOTTEN: f32 = 15.0;
/// Facing back along the path on the road (put there, or spun), it turns round slowly
/// (`TURN_SPEED`, m/s) and in as many goes as it takes: facing more than `TURN_BACK` (the
/// cosine) against the path's way, it backs up at opposite lock when its nose comes
/// within this far (m; and its braking distance) of the road's edge, and goes forwards
/// again when its tail does. Driving on into the verge, it ran the nose up the bank, the
/// light front wheel spinning, stuck for good. (Across the road, more than a car's length
/// wide only by a little, it drives on: it would back and fill on the spot.)
const TURN_EDGE: f32 = 0.3;
const TURN_SPEED: f32 = 3.0;
const TURN_BACK: f32 = -0.3;

/// Getting out of being stuck.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Recovery {
    /// R pressed this long ago (s): waiting for the helicopter.
    Reset(f32),
    /// Backing out at `lock` (the steering axis) for `length` (s), `t` of it done (in
    /// reverse; `waited` getting there).
    Reverse {
        t: f32,
        waited: f32,
        length: f32,
        lock: f32,
        /// Then it stands this long (s) before going on.
        wait: f32,
        /// Turning round on the road (`TURN_EDGE`): done once its tail nears the edge.
        turning: bool,
        /// Backing off as far as here along the path (m), if it's a distance it backs off
        /// (or up to a car behind it).
        back_to: Option<f32>,
    },
    /// Standing this long more (s), making way.
    Wait(f32),
}

/// Another car as an AI driver sees it from the path: how far ahead its middle is (m along
/// the path; behind is negative), how far left of the path, how fast it goes along it
/// (m/s), and how far its box reaches along and across it (half, m).
#[derive(Clone, Copy, Debug)]
struct Seen {
    ahead: f32,
    left: f32,
    speed: f32,
    along: f32,
    across: f32,
}

impl Seen {
    /// Whether it stands, or only rolls back slowly (out of gear on a slope).
    fn stands(&self) -> bool {
        (-ROLLS_BACK..STANDING).contains(&self.speed)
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
    /// The wheel angle it holds to stay on its offset (rad): in a long bend at speed a car
    /// runs wider than its wheels point.
    trim: f32,
    /// Time since the last gear press (s).
    since_shift: f32,
    /// How far left of the path it drives now (m), and the offset it's moving to.
    offset: f32,
    wanted: f32,
    /// How fast the offset moves (m/s, leftwards).
    offset_rate: f32,
    /// How long it's been slow with the throttle on, far off the path, facing the wrong
    /// way (s).
    slow: f32,
    off: f32,
    /// How far off the path it was when it began to count as off (m).
    off_from: f32,
    /// How long it's stood behind a car in its way that it wants to go round (s).
    blocked: f32,
    /// Where along the path it last got on by `PROGRESS` (m; none: not yet, or set down
    /// since), and how long ago that was (s).
    progress_at: Option<f32>,
    no_progress: f32,
    wrong: f32,
    /// Getting out of being stuck, if it is; how many times it was lately, and how long
    /// it's driven since the last (s).
    recovery: Option<Recovery>,
    tries: u32,
    since_stuck: f32,
    /// How long before it presses R again (s), after R did nothing.
    no_reset: f32,
    /// How many times it got stuck in all.
    pub stuck: u32,
    /// Whether the helicopter had the car the step before.
    was_taken: bool,
    /// The throttle it gave the step before.
    throttle: f32,
    /// The others as it sees them (kept for the memory).
    seen: Vec<Seen>,
    /// The radius its car turns at full lock (m, the rear axle's).
    radius: f32,
    /// How much nearer than it takes to swing out round it a standing car in its way is
    /// (m; 0: none).
    short: f32,
    /// How far past the room it may go onto the verge now (m), past a car standing ahead.
    verge: f32,
    /// The gap to the car behind it in line with it (m; infinite: none).
    behind: f32,
    /// How long a car in its way has stood (s).
    stood: f32,
    /// Its car's heading along and left of the path's way (a unit vector).
    facing: Vec2,
    /// How long its engine has been off (s).
    starting: f32,
    /// On its way at will (`roam`): it stops at its path's end behind whoever stands there
    /// (not abreast, as after a race), and where it's stuck or faces back it gives up
    /// (`gave_up`), for the driver to find it a way out.
    roams: bool,
    /// The others are after it (a hunt's hunted), a touch counting or not: `evade` instead of
    /// racing's manners.
    evades: Option<bool>,
    gave_up: bool,
    /// The traffic by its path, and what it does about it.
    among: traffic::Among,
}

/// Whether the car's engine is off but would start: switched off by a crash, stalled.
pub(super) fn can_start(car: &Car) -> bool {
    let drivetrain = &car.drivetrain;
    !drivetrain.running && !drivetrain.dead(&car.setup.engine) && !car.fuel.dry(&car.setup.tank)
}

/// `input` starting its engine, `off` for so long (s), once it's noticed (`NOTICES`): an
/// automatic's lever where the starter turns, then the ignition held (let go first, if it was
/// held as the engine went off). `since_shift`: how long ago (s) the lever was last moved.
pub(super) fn start(
    mut input: DriverInput,
    car: &Car,
    off: f32,
    since_shift: &mut f32,
) -> DriverInput {
    if off < NOTICES {
        return input;
    }
    let presses = car.drivetrain.presses_to_start(&car.setup.engine);
    if presses != 0 && *since_shift >= SHIFT_AGAIN {
        input = input.shifting(presses);
        *since_shift = 0.0;
    }
    input.ignition_held = presses == 0 && !car.switching_off;
    input
}

impl Brain {
    /// A driver of a car built as `setup` on `path`, with `skill` (1: all the grip it
    /// reckons the tires have; less is slower) and `reaction` (s after the green light),
    /// on roads `wet` as they are as it sets off (it keeps to that for the race: the
    /// weather changes over game hours).
    pub fn new(path: Arc<Path>, setup: &CarSetup, skill: f32, reaction: f32, wet: f32) -> Self {
        let grip = Grip::of(setup).wet(setup, wet).times(skill);
        let profile = Profile::new(&path, grip);
        Self {
            path,
            profile,
            grip,
            reaction,
            s: None,
            since_green: None,
            integral: 0.0,
            trim: 0.0,
            since_shift: SHIFT_AGAIN,
            offset: 0.0,
            wanted: 0.0,
            offset_rate: 0.0,
            slow: 0.0,
            off: 0.0,
            off_from: 0.0,
            blocked: 0.0,
            progress_at: None,
            no_progress: 0.0,
            wrong: 0.0,
            recovery: None,
            tries: 0,
            stuck: 0,
            since_stuck: 0.0,
            no_reset: 0.0,
            was_taken: false,
            throttle: 0.0,
            seen: Vec::new(),
            radius: 1.0 / Turns::of(setup).tightest,
            short: 0.0,
            verge: 0.0,
            behind: f32::INFINITY,
            stood: 0.0,
            facing: Vec2::X,
            starting: 0.0,
            roams: false,
            evades: None,
            gave_up: false,
            among: traffic::Among::default(),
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

    /// The input for the car's next step, from its state now and what it knows of the
    /// rest (`sense`).
    pub fn think(&mut self, car: &Car, sense: &Sense) -> DriverInput {
        let dt = STEP;
        let path = Arc::clone(&self.path);
        let path = &*path;
        let mut input = DriverInput {
            traction_control: true,
            abs: true,
            ..DriverInput::for_car(car)
        };
        if sense.taken {
            // The helicopter has the car: nothing to do (its place is found afresh once
            // it's set down).
            self.was_taken = true;
            self.recovery = None;
            (self.slow, self.off, self.wrong) = (0.0, 0.0, 0.0);
            (self.progress_at, self.no_progress) = (None, 0.0);
            self.integral = 0.0;
            self.starting = 0.0;
            return input;
        }
        let position = car.body.position.xz();
        let forward = (car.body.rotation * Vec3::NEG_Z)
            .xz()
            .normalize_or(Vec2::NEG_Y);
        let left = Vec2::new(forward.y, -forward.x);
        let speed = car.forward_speed();

        // Where along the path: near where it was, or anywhere the first time (or when it
        // was put far away, or set down by the helicopter).
        let jumped = std::mem::take(&mut self.was_taken);
        let (s, distance) = match self.s {
            Some(s) if !jumped => {
                let near = path.nearest(position, s - SEARCH_BACK, s + SEARCH_AHEAD);
                if near.1 < 25.0 {
                    near
                } else {
                    path.nearest_facing(position, forward)
                }
            }
            _ => path.nearest_facing(position, forward),
        };
        if self.s.is_none() || jumped {
            // Off where it is (beside the line on the grid, say), not straight back to it.
            self.offset = self
                .room(path, s, car)
                .clamp_now(self.off_left(path, s, position));
            self.wanted = self.offset;
            self.offset_rate = 0.0;
        }
        self.s = Some(s);
        let (_, way, side) = path.frame(s);
        let off_left = (position - path.point(s)).dot(side);

        // The start: in gear during the countdown, off a reaction time after the green.
        self.since_shift += dt;
        self.no_reset = (self.no_reset - dt).max(0.0);
        if car.hold > 0.0 {
            self.since_green = None;
            self.integral = 0.0;
        } else {
            *self.since_green.get_or_insert(0.0) += dt;
        }
        let gear = car.drivetrain.selected_gear();
        // Its engine off (a crash): started again first. (One that doesn't start in a while,
        // or can't, leaves it stuck, for R.)
        self.starting = if car.drivetrain.running {
            0.0
        } else {
            self.starting + dt
        };
        let starting = can_start(car) && self.starting < START_GIVE_UP;
        if self.recovery.is_none()
            && !starting
            && gear <= 0
            && car.hold < IN_GEAR_BEFORE
            && self.since_shift >= SHIFT_AGAIN
        {
            input = input.shifting(car.drivetrain.presses_to_race(&car.setup.engine));
            self.since_shift = 0.0;
        }
        if starting {
            input = start(input, car, self.starting, &mut self.since_shift);
        }
        let going = self.since_green.is_some_and(|t| t >= self.reaction);
        let finished = !path.looped && s >= path.length;

        // The others: where to be across the road, and how fast the car in the way lets
        // it go.
        let wanted_speed = self.profile.at(path, s + SPEED_AHEAD * speed.max(0.0));
        let me = Other::of(&car.body, &car.setup.hull);
        let room = self.room(path, s, car);
        if going {
            self.see(path, s, &me, sense.others);
        } else {
            self.seen.clear();
        }
        self.behind = self.behind(off_left, &me);
        let follow = if going && self.recovery.is_none() {
            // (Pulling up at a sprint's run-out's end.)
            let to_go = path.left(s);
            let end = (to_go < PULLS_UP && !self.roams)
                .then(|| (to_go, road_at(path, s + to_go, car.setup.hull.half.x, 0.0)));
            let most = self.plan(room, off_left, speed, (wanted_speed, end), &me);
            self.among(path, (s, off_left, speed), &me, most)
        } else {
            // (A car standing in its way still stands while it backs off.)
            self.short = 0.0;
            if !going {
                self.stood = 0.0;
            }
            f32::INFINITY
        };
        if !going {
            self.offset = room.clamp_now(off_left);
            self.wanted = self.offset;
            self.offset_rate = 0.0;
        }
        // Across the road smoothly: speeding up and slowing down sideways at
        // `SIDEWAYS_ACCEL`, so it comes to the wanted offset without overshooting it.
        let mut most = (SIDEWAYS.0 + SIDEWAYS.1 * speed.abs()).min(SIDEWAYS.2);
        if self.among.minds {
            most = most.min(traffic::sideways(speed.max(0.0)));
        }
        let to_go = self.wanted - self.offset;
        let rate = (2.0 * SIDEWAYS_ACCEL * to_go.abs()).sqrt().min(most) * to_go.signum();
        let change = SIDEWAYS_ACCEL * dt;
        self.offset_rate += (rate - self.offset_rate).clamp(-change, change);
        self.offset += self.offset_rate * dt;
        // (Never outside the room, as it narrows; nor the verge it may use.)
        let within = room.wide(self.verge).clamp_now(self.offset);
        if within != self.offset {
            (self.offset, self.offset_rate) = (within, 0.0);
        }
        // (On a lane among traffic it's there already, and goes on across the road as that does.)
        if let Some((_, rate)) = self.among.lane {
            (self.offset, self.offset_rate) = (self.wanted, rate);
        }
        let offset = self.offset;
        let lane = self.among.lane.map(|(lane, _)| lane);

        // Steering: pure pursuit from the rear axle to a point ahead on the path (at the
        // offset).
        let wheelbase = car.setup.rear_z - car.setup.front_z;
        let rear = position - forward * car.setup.rear_z;
        // A point the car can reach: farther ahead while the arc to it is tighter than the
        // car turns (else it would circle round it, as from a grid spot facing elsewhere).
        let tightest = 1.0 / self.radius;
        // Off the road and stuck again and again (below an embankment, say), it makes for
        // a point farther along each time, to find another way up.
        let half = path.width(s) / 2.0;
        let detour = if distance > half + 2.0 {
            DETOUR * self.tries.saturating_sub(2).min(DETOURS) as f32
        } else {
            0.0
        };
        let mut look = LOOK_TIME * speed.max(0.0) + LOOK_LEAST + detour;
        let (mut curvature, target) = loop {
            let (point, _, side) = path.frame(s + look);
            // (Never at a point off the road there, nor too near what stands by it: the
            // road turns, the offset follows the room only so fast.)
            let (least, most) = road_at(path, s + look, car.setup.hull.half.x, self.verge);
            let aside = lane.map_or(offset, |lane| lane + path.middle(s + look));
            let target = point + side * aside.clamp(least, most);
            let to = target - rear;
            let (x, y) = (to.dot(forward), to.dot(left));
            let curvature = 2.0 * y / (x * x + y * y).max(1.0);
            if curvature.abs() <= tightest || look >= LOOK_MOST + detour {
                break (curvature, target);
            }
            look += LOOK_STEP;
        };
        // On the path, the arc to a point ahead is the path's bend averaged over the
        // look-ahead: into a bend it turns in early and cuts its inside. So the arc's
        // difference from the one it would take on the path, facing its way, is what's
        // steered by, on top of the path's own bend (a little ahead, for the steering's
        // lag).
        let mut bend = 0.0;
        if detour == 0.0 && forward.dot(way) > FEED_FACING {
            let on = path.point(s) + side * offset - way * car.setup.rear_z;
            // (What's left of the road's own swing across the line is steered as well.)
            let target = if lane.is_some() {
                let (point, _, side) = path.frame(s + look);
                point + side * offset
            } else {
                target
            };
            let to = target - on;
            let (x, y) = (to.dot(way), to.dot(side));
            let arc = 2.0 * y / (x * x + y * y).max(1.0);
            let k = path.value(&path.curvature, s + FEED_LEAD * speed.max(0.0));
            bend = k / (1.0 - k * offset).max(0.3);
            curvature += bend - arc;
        }
        let yaw_rate = car.body.angular_velocity.y;
        let wanted_yaw = speed * curvature;
        // Back towards the path (at the offset) when off it.
        // (Only facing the path's way: facing across or against it, the same turn would
        // take it farther off.)
        let back = if detour > 0.0 {
            0.0
        } else {
            let drifting = car.body.velocity.xz().dot(side) - self.offset_rate;
            let off = off_left - offset + DRIFT_LEAD * drifting;
            maths::atan(CROSS_TRACK * off / (speed.max(0.0) + CROSS_TRACK_SPEED))
                * forward.dot(way).max(0.0)
        };
        self.trim = if speed < TRIM_FROM || self.recovery.is_some() || detour > 0.0 {
            0.0
        } else if self.offset_rate.abs() > TRIM_MOVING {
            self.trim
        } else {
            (self.trim + back * dt / TRIM_TIME).clamp(-TRIM_MOST, TRIM_MOST)
        };
        let wheel = maths::atan(wheelbase * curvature)
            - YAW_DAMPING * (yaw_rate - wanted_yaw)
            - back
            - self.trim;
        let steer = (wheel / car.setup.max_steer).clamp(-1.0, 1.0);
        input.steer = steer;

        // Pedals: a PI loop on the speed aimed for a little ahead.
        // No faster than the turn back to the path allows either (off it, or facing
        // elsewhere, as on a grid spot beside the road; the path's own bend is the
        // profile's), than the corners ahead allow at the offset, or than the car in the
        // way lets it.
        // (All on the grip the ground under the line gives.)
        let hold = path.value(&path.going.hold, s);
        let turn = (self.grip.lateral * hold / (curvature - bend).abs().max(1e-6)).sqrt();
        let mut aimed = wanted_speed.min(turn).min(follow);
        // (Turning round on the road: slowly.)
        let (edge_right, edge_left) = path.edges_at(s);
        let on_road = (edge_right..edge_left).contains(&off_left);
        let facing_back = on_road && forward.dot(way) < 0.0;
        if facing_back {
            aimed = aimed.min(TURN_SPEED);
        }
        if offset.abs() > 0.3 {
            for d in CORNERS_AHEAD {
                let k = path.value(&path.curvature, s + d);
                let k = k / (1.0 - k * offset).max(0.3);
                let v = (self.grip.lateral * hold / k.abs().max(1e-6)).sqrt();
                aimed = aimed.min((v * v + 2.0 * self.grip.braking * hold * d).sqrt());
            }
        }
        #[cfg(test)]
        {
            self.among.slows = if aimed > speed + 1.0 {
                "gains "
            } else if aimed >= wanted_speed {
                "profile "
            } else if aimed >= follow {
                "follow "
            } else if aimed >= turn {
                "turn "
            } else {
                "corner "
            };
        }
        let error = aimed - speed;
        if going {
            self.integral =
                (self.integral + SPEED_I * error * dt).clamp(-SPEED_I_MOST, SPEED_I_MOST);
            let u = SPEED_P * error + self.integral;
            if u >= 0.0 {
                // Easing off while the car slides sideways (the rear stepping out).
                let sideways = car.body.velocity.xz().dot(left);
                let slip = maths::atan(sideways.abs() / speed.abs().max(3.0));
                let ease =
                    (1.0 - (slip - SLIDE_EASE.0) / (SLIDE_EASE.1 - SLIDE_EASE.0)).clamp(0.0, 1.0);
                // And while it turns quicker than it means to (the rear coming round
                // before it slides far).
                let over = yaw_rate.abs() - wanted_yaw.abs();
                let calm = (1.0 - (over - YAW_EASE.0) / (YAW_EASE.1 - YAW_EASE.0)).clamp(0.0, 1.0);
                // Nor while it runs wide, its front wheels turned as far as they go.
                let wide = if self.roams && wheel.abs() > car.setup.max_steer {
                    let under = (wanted_yaw - yaw_rate) * wheel.signum();
                    let share = |(from, to): (f32, f32), of: f32| {
                        ((of - from) / (to - from)).clamp(0.0, 1.0)
                    };
                    1.0 - share(WIDE_EASE, under) * share(WIDE_SPEED, speed)
                } else {
                    1.0
                };
                input.throttle = u.min(1.0) * ease.min(calm).min(wide);
            } else {
                input.brake = (-u).min(1.0);
            }
        } else {
            input.brake = 1.0;
        }

        if starting {
            input.throttle = 0.0;
            if speed.abs() < STARTING_ROLLS {
                input.brake = 1.0;
            }
            self.integral = 0.0;
            self.throttle = 0.0;
            return input;
        }

        // Stuck: R if the race allows it, else backing out.
        // Not getting on along the path, however it comes (backing off and coming up to a
        // car that waits for it to make way, say).
        if going && !finished {
            match self.progress_at {
                Some(at) if path.ahead(at, s) < PROGRESS => self.no_progress += dt,
                _ => (self.progress_at, self.no_progress) = (Some(s), 0.0),
            }
        }
        if going && !finished && self.recovery.is_none() {
            let count = |t: f32, now: bool| if now { t + dt } else { 0.0 };
            self.slow = count(self.slow, speed.abs() < STUCK_SPEED && self.throttle > 0.2);
            // (Off while it isn't getting nearer: by `OFF_NEARER` since it began.)
            if self.off == 0.0 || distance < self.off_from - OFF_NEARER {
                self.off_from = distance;
                self.off = 0.0;
            }
            self.off = count(self.off, distance > half + OFF_REACH);
            self.wrong = count(self.wrong, forward.dot(way) < WRONG_ANGLE);
            // Standing behind a car in its way: wanting to go round it, too near to turn
            // out, it backs off a little first (at opposite lock); a while without (a car
            // that waits for it to make way), it backs off straight.
            let by = (self.wanted - off_left).abs() > BLOCKED_ASIDE;
            // (Behind traffic the driver looks for another way: `Among::waits`.)
            let queues = self.among.waits > 0.0;
            if queues {
                (self.slow, self.no_progress) = (0.0, 0.0);
            }
            self.blocked = count(
                self.blocked,
                speed.abs() < STUCK_SPEED && follow < 1.0 && !queues,
            );
            // Too near a car standing in its way to swing out round it: straight back as far
            // as it takes. (Not for ever: against something behind it, say.)
            let short = (self.short + SHORT_MORE).min(self.behind - BEHIND_GAP);
            if self.short > SHORT_LEAST
                && short > SHORT_LEAST
                && speed.abs() < STUCK_SPEED
                && self.no_progress < NO_PROGRESS
            {
                self.blocked = 0.0;
                self.recovery = Some(Recovery::Reverse {
                    t: 0.0,
                    waited: 0.0,
                    length: REVERSE_MOST,
                    lock: 0.0,
                    wait: 0.0,
                    turning: false,
                    back_to: Some(s - short),
                });
            }
            if self.recovery.is_none()
                && ((by && self.blocked >= BLOCKED_TIME) || self.blocked >= BLOCKED_WAIT)
            {
                self.blocked = 0.0;
                let mut back = self.backing_out(steer);
                if let Recovery::Reverse {
                    length, lock, wait, ..
                } = &mut back
                {
                    *length = BACK_OFF;
                    if !by {
                        (*lock, *wait) = (0.0, MAKE_WAY);
                    }
                }
                self.recovery = Some(back);
            }
            // Turning round on the road, the nose near its edge: back up at opposite lock.
            let reach = car.setup.hull.half.z;
            let nose = off_left + forward.dot(side) * reach;
            let stopping = maths::powi(speed.max(0.0), 2) / (2.0 * self.grip.braking);
            let edge = TURN_EDGE + stopping;
            if self.recovery.is_none()
                && facing_back
                && forward.dot(way) < TURN_BACK
                && (nose > edge_left - edge || nose < edge_right + edge)
            {
                let lock = if steer.abs() > 0.2 {
                    -steer.signum()
                } else {
                    // (Swinging the nose round towards the path's way.)
                    forward.perp_dot(way).signum()
                };
                self.wrong = 0.0;
                self.gave_up = self.roams;
                self.recovery = Some(Recovery::Reverse {
                    t: 0.0,
                    waited: 0.0,
                    length: REVERSE_MOST,
                    lock,
                    wait: 0.0,
                    turning: true,
                    back_to: None,
                });
            }
            self.since_stuck += dt;
            if self.since_stuck > TRIES_FORGOTTEN {
                self.tries = 0;
            }
            if self.recovery.is_none()
                && (self.slow >= SLOW_TIME
                    || self.off >= OFF_TIME
                    || self.wrong >= WRONG_TIME
                    || self.no_progress >= NO_PROGRESS)
            {
                (self.slow, self.off, self.wrong) = (0.0, 0.0, 0.0);
                (self.progress_at, self.no_progress) = (None, 0.0);
                self.tries += 1;
                self.stuck += 1;
                self.since_stuck = 0.0;
                self.gave_up = self.roams;
                self.recovery = Some(if sense.resets && self.no_reset <= 0.0 {
                    Recovery::Reset(0.0)
                } else {
                    self.backing_out(steer)
                });
            }
        }
        self.throttle = input.throttle;
        match self.recovery {
            Some(Recovery::Reset(t)) => {
                if t == 0.0 {
                    input = input.pressing(Button::Reset, 1);
                }
                input.throttle = 0.0;
                input.brake = 1.0;
                self.recovery = Some(Recovery::Reset(t + dt));
                if t + dt > RESET_WAIT {
                    // No helicopter came.
                    self.no_reset = NO_RESET;
                    self.recovery = Some(self.backing_out(steer));
                }
            }
            Some(Recovery::Reverse {
                t,
                waited,
                length,
                lock,
                wait,
                turning,
                back_to,
            }) => {
                input.steer = lock;
                input.throttle = 0.0;
                input.brake = 0.0;
                let (mut t, mut waited) = (t, waited);
                // (Turning round: forwards again once the tail nears the road's edge.)
                let (edge_right, edge_left) = path.edges_at(s);
                let tail = off_left - forward.dot(side) * car.setup.hull.half.z;
                let stopping = maths::powi(speed.min(0.0), 2) / (2.0 * self.grip.braking);
                let edge = TURN_EDGE + stopping;
                if turning && t > 0.0 && (tail > edge_left - edge || tail < edge_right + edge) {
                    t = length;
                }
                // (Backed off as far as it meant to, or up to a car behind it.)
                if back_to.is_some_and(|to| path.ahead(to, s) <= 0.0)
                    || (t > 0.0
                        && self.behind
                            < BEHIND_GAP + maths::powi(speed, 2) / (2.0 * self.grip.braking))
                {
                    t = length;
                }
                if t < length && waited < REVERSE_GIVE_UP {
                    if gear >= 0 {
                        // Stopped first, then into reverse.
                        input.brake = 1.0;
                        waited += dt;
                        if speed.abs() < REVERSE_SPEED_SHIFT && self.since_shift >= SHIFT_AGAIN {
                            let presses = car.drivetrain.presses_to(&car.setup.engine, -1);
                            input = input.shifting(presses);
                            self.since_shift = 0.0;
                        }
                    } else {
                        t += dt;
                        if -speed < REVERSE_TOP {
                            input.throttle = REVERSE_THROTTLE;
                        } else {
                            input.brake = 0.5;
                        }
                    }
                    self.recovery = Some(Recovery::Reverse {
                        t,
                        waited,
                        length,
                        lock,
                        wait,
                        turning,
                        back_to,
                    });
                } else {
                    // Done: stopped, then on (forwards again), or first making way.
                    input.brake = 1.0;
                    if speed.abs() < 0.5 {
                        self.recovery = (wait > 0.0).then_some(Recovery::Wait(wait));
                        self.integral = 0.0;
                        self.offset = room.clamp_now(off_left);
                        self.wanted = self.offset;
                        self.offset_rate = 0.0;
                    }
                }
            }
            Some(Recovery::Wait(t)) => {
                input.throttle = 0.0;
                input.brake = 1.0;
                self.recovery = (t > dt).then_some(Recovery::Wait(t - dt));
            }
            None => {}
        }
        input
    }

    /// Backing out, for the `tries`th time, the car steering `steer` (the axis) forwards:
    /// at opposite lock (the nose swings round towards the way it wants to go), each third
    /// time the other way, longer each time.
    fn backing_out(&self, steer: f32) -> Recovery {
        let tries = self.tries.max(1);
        let mut lock = if steer.abs() > 0.2 {
            -steer.signum()
        } else if tries.is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        if tries.is_multiple_of(3) {
            lock = -lock;
        }
        let length = (REVERSE_TIME + REVERSE_MORE * (tries - 1) as f32).min(REVERSE_MOST);
        Recovery::Reverse {
            t: 0.0,
            waited: 0.0,
            length,
            lock,
            wait: 0.0,
            turning: false,
            back_to: None,
        }
    }

    /// How far left of the path at `s` (m along) the car at `p` is.
    fn off_left(&self, path: &Path, s: f32, p: Vec2) -> f32 {
        let (point, _, side) = path.frame(s);
        (p - point).dot(side)
    }

    /// The offsets from the path (m, left) the car's middle can be at `s` and over the
    /// next stretch: within the road, `SIDE_MARGIN` from its edges (as they close in ahead,
    /// no farther out than it can come back from in time), and as far from the houses,
    /// trees and fences as the line keeps (`Path::clear`) from a little behind to
    /// `ROOM_AHEAD` ahead (and `WALLS_TIME` at its speed); the line itself always.
    fn room(&self, path: &Path, s: f32, car: &Car) -> Room {
        let half = car.setup.hull.half.x;
        let ahead = s + ROOM_AHEAD;
        // (The edges a little ahead count too: the line crosses the road, so they move across
        // it as the car goes on.)
        let (mut right, mut left) = path.edges_at(s);
        let speed = car.forward_speed().max(0.0);
        let reach = EDGES_TIME * speed;
        for i in 1..=(reach / SPACING).ceil() as usize {
            let (r, l) = path.edges_at(s + (i as f32 * SPACING).min(reach));
            (right, left) = (right.max(r), left.min(l));
        }
        // (And where the road narrows farther ahead, as from a junction's mouth into a
        // lane: no farther out than it can come back from by the time it gets there, at
        // the rate its offset moves across and the car following it `FOLLOWS_LATE`.
        // Where the road is narrowest within `MERGE_TIME` is what two side by side have.)
        let mut narrowest = left - right;
        if speed > 1.0 {
            let most = (SIDEWAYS.0 + SIDEWAYS.1 * speed).min(SIDEWAYS.2);
            for i in 1..=(NARROWS_TIME * speed / SPACING).ceil() as usize {
                let d = i as f32 * SPACING;
                let can = across(d / speed - FOLLOWS_LATE, most);
                let (r, l) = path.edges_at(s + d);
                (right, left) = (right.max(r - can), left.min(l + can));
                if d < MERGE_TIME * speed {
                    narrowest = narrowest.min(l - r);
                }
            }
        }
        let (road_right, road_left) = (right + half + SIDE_MARGIN, left - half - SIDE_MARGIN);
        // (The houses, trees and fences ahead as far as it takes to move across in time.)
        let walls_ahead = ahead + WALLS_TIME * car.forward_speed().max(0.0);
        let (right, left) = path.clear_between(s - car.setup.hull.half.z, walls_ahead);
        // (The line itself is always within: where the road turns sharply, its centre
        // and width here say little of the room the line has across the corner.)
        let walls = (right.min(0.0), left.max(0.0));
        // (Through bends ahead it keeps nearer the line: there the line crosses the road
        // and the room moves across it quicker than the car follows.)
        let bend = (CORNERS_AHEAD.iter())
            .map(|d| path.value(&path.curvature, s + d).abs())
            .fold(0.0, f32::max);
        // (Slowly, as round a car standing in its way before a bend, it follows the room
        // well: open up to `CLEARANCE_SPEED`.)
        let shut = ((bend - BEND_SHUTS.0) / (BEND_SHUTS.1 - BEND_SHUTS.0)).clamp(0.0, 1.0);
        let slowly = (car.forward_speed().abs() / CLEARANCE_SPEED).min(1.0);
        // (Among traffic it needs all of the road.)
        let open = if self.among.minds {
            1.0
        } else {
            1.0 - shut * slowly
        };
        Room {
            right: road_right.max(walls.0).min(0.0) * open,
            left: road_left.min(walls.1).max(0.0) * open,
            walls,
            narrowest: narrowest - 2.0 * (half + SIDE_MARGIN),
        }
    }

    /// The others near the car (`me`, `s` m along the path) as seen from the path.
    fn see(&mut self, path: &Path, s: f32, me: &Other, others: &[Other]) {
        self.seen.clear();
        let (_, way, side) = path.frame(s);
        self.facing = Vec2::new(me.forward.dot(way), me.forward.dot(side));
        for other in others {
            let guess = s + (other.at - me.at).dot(way);
            let (along, distance) = path.nearest(other.at, guess - SEE_WINDOW, guess + SEE_WINDOW);
            if distance > SEE_OFF {
                continue;
            }
            let (point, way, side) = path.frame(along);
            let (c, n) = (
                other.forward.dot(way).abs(),
                other.forward.perp_dot(way).abs(),
            );
            self.seen.push(Seen {
                ahead: path.ahead(s, along),
                left: (other.at - point).dot(side),
                speed: other.velocity.dot(way),
                along: other.half_length * c + other.half_width * n,
                across: other.half_length * n + other.half_width * c,
            });
        }
    }

    /// The gap to the nearest car behind it in line with it (`my_left` of the path; m,
    /// infinite: none).
    fn behind(&self, my_left: f32, me: &Other) -> f32 {
        (self.seen.iter())
            .filter(|seen| {
                seen.ahead < 0.0
                    && (seen.left - my_left).abs() < me.half_width + seen.across + CLEARANCE_SLOW
            })
            .map(|seen| (-seen.ahead - me.half_length - seen.along).max(0.0))
            .fold(f32::INFINITY, f32::min)
    }

    /// Picks the offset to drive at (`wanted`) among those in `room`: as fast as the cars
    /// ahead let it go (`wanting` m/s, now `speed`, `my_left` of the path), near the path
    /// and where it's going, with room beside the cars alongside and not through them.
    /// Gives the speed the car in its way (at its offset now, or on the way to the
    /// wanted) lets it go.
    /// Near the end of a sprint's run-out (`end`) those who finished stand abreast, so it
    /// takes the lane, of as many as fit there, that's free farthest.
    fn plan(
        &mut self,
        room: Room,
        my_left: f32,
        speed: f32,
        (wanting, end): (f32, Option<End>),
        me: &Other,
    ) -> f32 {
        self.verge = 0.0;
        self.short = 0.0;
        if let Some(touch_counts) = self.evades {
            return self.evade(room, my_left, speed, me, touch_counts);
        }
        if self.seen.is_empty() && end.is_none() {
            self.stood = 0.0;
            self.wanted = room.clamp_now(0.0);
            return f32::INFINITY;
        }
        // Past a car crawling in the road it may plan to put a wheel on the verge, and past
        // one standing it may go there.
        let crawling =
            |most: f32| (self.seen.iter()).any(|seen| seen.ahead > 0.0 && seen.speed.abs() < most);
        if crawling(STANDING) {
            self.verge = VERGE;
        }
        let wide = room.wide(if crawling(CRAWL) { VERGE } else { 0.0 });
        // Slowly past a car standing still it squeezes by nearer.
        let slowly = (speed.abs() / CLEARANCE_SPEED).min(1.0);
        let clearance = |seen: &Seen| {
            if seen.stands() {
                CLEARANCE_SLOW + (CLEARANCE - CLEARANCE_SLOW) * slowly
            } else {
                CLEARANCE
            }
        };
        let cost = |o: f32| {
            let mut cost = LINE_COST * o.abs()
                + KEEP_COST * (o - self.wanted).abs()
                + VERGE_COST * (o - room.clamp_now(o)).abs();
            let mut can = wanting;
            let mut free = end.map_or(f32::INFINITY, |(to_go, _)| to_go);
            for seen in &self.seen {
                let clear = me.half_width + seen.across + clearance(seen);
                let reach = me.half_length + seen.along;
                // A car behind coming up faster is alongside sooner.
                let behind = reach + 1.0 + (seen.speed - speed).max(0.0);
                if seen.ahead > -behind && seen.ahead < reach + 1.0 {
                    // Alongside: not across it, and room beside it.
                    let nearest = seen.left.clamp(my_left.min(o), my_left.max(o));
                    if (nearest - seen.left).abs() < clear {
                        cost += THROUGH_COST;
                    }
                    cost += BESIDE_COST * (clear + ROOM_BESIDE - (o - seen.left).abs()).max(0.0);
                } else if seen.ahead > 0.0 && (o - seen.left).abs() < clear {
                    let gap = seen.ahead - reach;
                    free = free.min(gap);
                    if seen.speed < -ONCOMING {
                        if gap < (speed.max(0.0) - seen.speed) * MEET_TIME {
                            can = 0.0;
                        }
                    } else if gap < FOLLOW_RANGE {
                        can = can.min(seen.speed.max(0.0));
                    }
                }
            }
            if let Some((to_go, _)) = end {
                cost += PULLS_UP_COST * (to_go - free);
            }
            cost + SLOWER_COST * (wanting - can).max(0.0)
        };
        // Beside a car ahead at speed where the road narrows soon (no room for both there):
        // it drops back behind it. (Slowly, as off the grid, they squeeze by.)
        let mut most = f32::INFINITY;
        for seen in &self.seen {
            let clear = me.half_width + seen.across + clearance(seen);
            let reach = me.half_length + seen.along + 1.0;
            if speed >= CLEARANCE_SPEED
                && (0.0..reach).contains(&seen.ahead)
                && room.narrowest < clear
            {
                most = most.min((seen.speed - DROP_BACK).max(0.0));
            }
        }
        let (right, left, count) = match end {
            Some((_, (right, left))) => {
                let lane = 2.0 * (me.half_width + CLEARANCE_SLOW);
                (right, left, ((left - right) / lane) as usize + 1)
            }
            None => (wide.right, wide.left, OFFSETS),
        };
        let spread = (0..count.min(OFFSETS))
            .map(|i| right + (left - right) * i as f32 / (count.max(2) - 1) as f32);
        let kept = [wide.clamp_now(self.wanted), room.clamp_now(0.0)];
        let kept = kept.into_iter().filter(|_| end.is_none());
        let (best, least) = (spread.chain(kept))
            .map(|o| (o, cost(o)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0.0, 0.0));
        if least >= THROUGH_COST {
            // Beside a car where the room narrows (every offset through it): where it is,
            // dropping back behind it if it's the one behind.
            self.wanted = my_left;
            for seen in &self.seen {
                let reach = me.half_length + seen.along + 1.0;
                if (0.0..reach).contains(&seen.ahead) {
                    most = most.min((seen.speed - DROP_BACK).max(0.0));
                }
            }
        } else {
            self.wanted = best;
        }
        // Following the car in its way.
        let (a, b) = (my_left.min(self.offset), my_left.max(self.offset));
        let braking = self.grip.braking * FOLLOW_BRAKING;
        let mut stands = false;
        for seen in &self.seen {
            let gap = seen.ahead - me.half_length - seen.along;
            let clear = me.half_width + seen.across + clearance(seen);
            if gap <= 0.0 || (seen.left.clamp(a, b) - seen.left).abs() >= clear {
                continue;
            }
            stands |= seen.stands() && gap < FOLLOW_RANGE;
            // A car that's stood in its way a while (not one pulling away) and that it means
            // to go round: on slowly while there's room to swing out (two arcs, `SWING`
            // times as wide as the lock turns, from where it is across to clear of it).
            let going_to = room.wide(self.verge).clamp_now(self.wanted);
            if seen.stands() && self.stood >= STOOD && (going_to - seen.left).abs() >= clear {
                // (Turning towards it by `φ` already, the first arc turns on to `θ`, the
                // second back to the path's way: across r(1 + cos φ - 2 cos θ), along
                // r(2 sin θ - sin φ).)
                let r = SWING * self.radius;
                let towards = (going_to - seen.left).signum();
                let (cos_phi, sin_phi) = (self.facing.x.max(0.0), self.facing.y * towards);
                let across = (clear - (my_left - seen.left).abs()).max(0.0);
                let cos = ((1.0 + cos_phi - across / r) / 2.0).clamp(-1.0, 1.0);
                let need = (r * (2.0 * (1.0 - cos * cos).sqrt() - sin_phi)).max(0.0);
                if gap > need - SHORT_LEAST {
                    most = most.min(SWING_SPEED);
                    continue;
                }
                // (Too near: no nearer, it backs off.)
                self.short = self.short.max(need - gap);
                most = 0.0;
                continue;
            }
            let (gap, lead) = if seen.speed < -ONCOMING {
                // Where they'd meet.
                let v = speed.max(1.0);
                (gap * v / (v - seen.speed), 0.0)
            } else {
                (gap, seen.speed.max(0.0))
            };
            let keep = FOLLOW_GAP + FOLLOW_TIME * speed.max(0.0);
            let closing = lead + (gap - keep) * FOLLOW_CLOSE;
            let stopping = (lead * lead + 2.0 * braking * (gap - FOLLOW_GAP).max(0.0)).sqrt();
            most = most.min(closing.min(stopping).max(0.0));
        }
        self.stood = if stands { self.stood + STEP } else { 0.0 };
        most
    }
}

/// Getting past those after it (`Brain::evade`): what's met within this long (s) counts, it keeps so
/// far from them (m), what each metre less costs, and going into them, where a touch counts and where not.
const EVADES_FOR: f32 = 4.0;
const EVADES_BY: (f32, f32) = (1.3, 0.4);
const NEAR_COST: (f32, f32) = (12.0, 3.0);
const INTO_COST: (f32, f32) = (200.0, 25.0);
/// Where a touch doesn't count it pushes on at so much more than their speed (m/s).
const PUSHES: f32 = 4.0;

impl Brain {
    /// `plan` for one the others are after: past them where the road has the most room, never
    /// following or giving way; up to the one it can't get by.
    fn evade(&mut self, room: Room, my_left: f32, speed: f32, me: &Other, counts: bool) -> f32 {
        let of = |pair: (f32, f32)| if counts { pair.0 } else { pair.1 };
        (self.verge, self.short, self.stood) = (0.0, 0.0, 0.0);
        // (Those it meets soon, and how soon: on the road ahead, or beside it.)
        let soon = |seen: &Seen| {
            let gap = seen.ahead.abs() - me.half_length - seen.along;
            let closing = if seen.ahead > 0.0 {
                speed - seen.speed
            } else {
                seen.speed - speed
            };
            let time = if gap < 1.0 {
                0.0
            } else {
                (gap - 1.0) / closing.max(0.01)
            };
            (seen.ahead > 0.0 || gap < 1.0) && time < EVADES_FOR
        };
        if !self.seen.iter().any(soon) {
            self.wanted = room.clamp_now(0.0);
            return f32::INFINITY;
        }
        self.verge = VERGE;
        let wide = room.wide(VERGE);
        let cost = |o: f32| {
            let mut cost = LINE_COST * o.abs()
                + KEEP_COST * (o - self.wanted).abs()
                + VERGE_COST * (o - room.clamp_now(o)).abs();
            for seen in self.seen.iter().filter(|seen| soon(seen)) {
                let touch = me.half_width + seen.across;
                let beside = seen.ahead.abs() < me.half_length + seen.along + 1.0;
                // (Beside it, it can't be crossed.)
                let nearest = if beside {
                    seen.left.clamp(my_left.min(o), my_left.max(o))
                } else {
                    o
                };
                let far = (nearest - seen.left).abs();
                if far < touch {
                    cost += of(INTO_COST) * (1.0 + (touch - far) / touch);
                }
                cost += of(NEAR_COST) * (touch + of(EVADES_BY) - far).max(0.0);
            }
            cost
        };
        let spread = (0..OFFSETS)
            .map(|i| wide.right + (wide.left - wide.right) * i as f32 / (OFFSETS - 1) as f32);
        let best = (spread.chain([wide.clamp_now(self.wanted), room.clamp_now(0.0)]))
            .map(|o| (o, cost(o)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        self.wanted = best.map_or(0.0, |(o, _)| o);
        let mut most = f32::INFINITY;
        for seen in self.seen.iter().filter(|seen| seen.ahead > 0.0) {
            let gap = seen.ahead - me.half_length - seen.along;
            let clear = me.half_width + seen.across + 0.1;
            if gap <= 0.0 || (self.wanted - seen.left).abs() >= clear {
                continue;
            }
            let theirs = seen.speed.max(0.0);
            let (to, gap) = if counts {
                (theirs, gap - FOLLOW_GAP)
            } else {
                (theirs + PUSHES, gap)
            };
            let braking = self.grip.braking * FOLLOW_BRAKING;
            most = most.min((to * to + 2.0 * braking * gap.max(0.0)).sqrt());
        }
        most
    }
}

/// How far right and left of the path (m) the middle of a car `half` wide (m) can be
/// `s` m along: within the road, `SIDE_MARGIN` from its edges, as far from the houses,
/// trees and fences as the line keeps; the line itself always.
/// (`verge` m farther past the edges, slowly past a standing car.)
fn road_at(path: &Path, s: f32, half: f32, verge: f32) -> (f32, f32) {
    let (edge_right, edge_left) = path.edges_at(s);
    let (right, left) = path.clear_between(s, s);
    (
        (edge_right + half + SIDE_MARGIN - verge)
            .max(right)
            .min(0.0),
        (edge_left - half - SIDE_MARGIN + verge).min(left).max(0.0),
    )
}

/// The offsets from the path (m, left) the car's middle can be at.
#[derive(Clone, Copy, Debug)]
struct Room {
    right: f32,
    left: f32,
    /// How far right and left the houses, trees and fences leave room (m; infinite where
    /// nothing stands near): the verge goes no farther.
    walls: (f32, f32),
    /// How far apart two cars' middles can be where the road is narrowest within
    /// `MERGE_TIME` (m).
    narrowest: f32,
}

impl Room {
    fn clamp_now(self, o: f32) -> f32 {
        o.clamp(self.right, self.left.max(self.right))
    }

    /// The room and `verge` m more either side, up to the houses, trees and fences.
    fn wide(self, verge: f32) -> Room {
        Room {
            right: (self.right - verge).max(self.walls.0).min(self.right),
            left: (self.left + verge).min(self.walls.1).max(self.left),
            ..self
        }
    }
}

/// The road's edges count over this long ahead at its speed (s).
const EDGES_TIME: f32 = 0.8;
/// And where they close in, over this long, less how far across it moves meanwhile (s),
/// the car following its offset this late (s).
const NARROWS_TIME: f32 = 3.0;
const FOLLOWS_LATE: f32 = 0.5;
/// Beside a car where the road ahead within this long (s) has no room for both, the one
/// behind drops back.
const MERGE_TIME: f32 = 2.5;

/// How far across the road (m) the offset moves in `t` s, from standing to standing (at
/// `SIDEWAYS_ACCEL`, `most` m/s at most), as `Brain::think` moves it.
fn across(t: f32, most: f32) -> f32 {
    let t = t.max(0.0);
    let speeding = most / SIDEWAYS_ACCEL;
    if t < 2.0 * speeding {
        SIDEWAYS_ACCEL * t * t / 4.0
    } else {
        most * (t - speeding)
    }
}

/// A bend within `CORNERS_AHEAD` sharper than the first (1/m) shuts the room across the
/// road towards the line, one as sharp as the second down to it.
const BEND_SHUTS: (f32, f32) = (0.02, 0.06);
/// The houses, trees and fences count over this far ahead (m) and this long more at its
/// speed (s).
const ROOM_AHEAD: f32 = 20.0;
const WALLS_TIME: f32 = 1.5;
/// Looking for another car's place along the path: this far either side of where it's
/// reckoned to be (m), and no farther off it than `SEE_OFF` (m).
const SEE_WINDOW: f32 = 16.0;
const SEE_OFF: f32 = 15.0;
/// Below this speed (m/s) it puts the car in reverse.
const REVERSE_SPEED_SHIFT: f32 = 1.0;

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

/// Half the width of the widest stock car of `catalogue` (m, its box's): the racing
/// line keeps room for it.
pub fn widest(catalogue: &crate::catalogue::Shared) -> f32 {
    (catalogue.trims.iter())
        .filter_map(|trim| CarSetup::looked_at(catalogue, &trim.car, &[]))
        .map(|setup| setup.hull.half.x)
        .fold(None, |most: Option<f32>, half| {
            Some(most.map_or(half, |m| m.max(half)))
        })
        .unwrap_or(1.0)
}

/// The trim a new AI driver drives (its place in `catalogue`'s): the start car's.
pub fn start_trim(catalogue: &crate::catalogue::Catalogue) -> u16 {
    catalogue.start as u16
}

/// What the AI driver in `slot` of a lobby's list is called.
pub fn name(slot: usize) -> String {
    NAMES[slot % NAMES.len()].to_string()
}

/// Each difficulty's skill (the share of the grip the profile counts on) and the
/// slowest reaction at the green light (s); a driver's are within `SKILL_SPREAD` and
/// `REACTION_SPREAD` below them, by a hash of the round and their slot.
const DIFFICULTY: [(f32, f32); 3] = [(0.78, 0.5), (0.88, 0.38), (0.96, 0.27)];
/// The best of them.
pub const BEST: u8 = 2;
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

/// A number from 0 to 1 for `of` in a round drawing its chances by `seed`: the same as often as it's
/// asked for, so what's chosen by it stays chosen.
fn luck(seed: u64, of: u64) -> f32 {
    (maths::splitmix(seed ^ maths::splitmix(of)) >> 40) as f32 / (1u64 << 24) as f32
}

/// An AI driver on the server.
pub enum Bot {
    /// A race's: the round's path, how good it is, and its brain once its car is there
    /// (made for that car).
    Racer {
        path: Arc<Path>,
        skill: f32,
        reaction: f32,
        brain: Option<Box<Brain>>,
    },
    /// A drag race's opponent.
    Dragster(Box<super::dragster::Driver>),
    /// A car of a round of the hunt or Infected.
    Chase(Box<chase::Player>),
}

impl Bot {
    pub fn new(path: Arc<Path>, skill: f32, reaction: f32) -> Self {
        Self::Racer {
            path,
            skill,
            reaction,
            brain: None,
        }
    }

    /// A drag race's AI opponent (see `dragster::Driver::new`).
    pub fn dragster(
        strip: Arc<super::drag::Strip>,
        lane: usize,
        green: f64,
        level: u8,
        seed: u64,
    ) -> Self {
        let driver = super::dragster::Driver::new(strip, lane, green, level, seed);
        Self::Dragster(Box::new(driver))
    }

    /// Where its car is along the path (m), once it's driving (a race's).
    pub fn along(&self) -> Option<f32> {
        match self {
            Self::Racer { brain, .. } => brain.as_deref().and_then(Brain::along),
            Self::Dragster(_) | Self::Chase(_) => None,
        }
    }

    /// The input for `car`'s next step. The first time, a racer's brain is made for the
    /// car; the car is set up the AI's way (`Brain::prepare`).
    pub fn drive(&mut self, car: &mut Car, sense: &Sense) -> DriverInput {
        match self {
            Self::Racer {
                path,
                skill,
                reaction,
                brain,
            } => {
                // (Every step: a car set down by the helicopter is made afresh.)
                Brain::prepare(car);
                let brain = brain.get_or_insert_with(|| {
                    let wet = car.climate.map_or(0.0, |climate| climate.now().1);
                    Box::new(Brain::new(path.clone(), &car.setup, *skill, *reaction, wet))
                });
                brain.think(car, sense)
            }
            // (It shifts and works the clutch itself.)
            Self::Dragster(driver) => driver.drive(car, sense.now, sense.terrain),
            Self::Chase(player) => player.drive(car, sense),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::{CarSetup, ResetRule};
    use crate::events::race::{COUNTDOWN, Course};

    /// The RING test route, resolved along the roads.
    pub(super) fn ring(terrain: &Terrain) -> Course {
        let mut events = crate::events::parse(crate::events::tests::RING).unwrap();
        crate::events::resolve(&mut events, terrain).unwrap();
        Course::new(&events[0].routes[0], 2)
    }

    /// The car built as `setup` at `skill` round the RING alone (two laps, as
    /// `drive_route` judges it), at a sane pace (over 45 km/h on the flying lap).
    fn laps(name: &str, setup: CarSetup, skill: f32) {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let field = drive_route(&terrain, &course, "RING", &[(name.into(), setup, skill)]);
        assert_eq!(field[0].log.laps.len(), 2, "{name}: {:?}", field[0].log);
        let pace = course.length() / field[0].log.laps[1] * 3.6;
        assert!(pace > 45.0, "{name}: {pace:.0} km/h");
    }

    #[test]
    fn an_ai_driver_laps_the_ring() {
        let catalogue = crate::catalogue::builtin();
        laps("Vireo B16", CarSetup::start_car(&catalogue), 1.0);
    }

    /// In heavy rain, the road soaked, a bot still gets round the ring cleanly, counting on
    /// the grip its tires keep in the wet.
    #[test]
    fn an_ai_driver_gets_round_the_ring_in_the_rain() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let timeline = crate::weather::Timeline {
            seed: 1,
            source: crate::weather::Source::Fixed(crate::weather::Kind::HeavyRain),
        };
        let rain = crate::weather::Climate::at(timeline, 48.0, 14.0 * 3600.0);
        let catalogue = crate::catalogue::builtin();
        let setup = CarSetup::start_car(&catalogue);
        let cars = [("Vireo B16".to_string(), setup, 1.0)];
        let field = drive_in(&terrain, &course, "RING", &cars, Some(rain));
        for ((name, ..), racer) in cars.iter().zip(&field) {
            assert_eq!(racer.log.touched, 0, "{name} touched: {:?}", racer.log);
            assert_eq!(racer.log.laps.len(), 2, "{name}'s laps: {:?}", racer.log);
            let trouble = (racer.brain.stuck, racer.rescues);
            assert_eq!(trouble, (0, 0), "{name} got stuck: {:?}", racer.log);
        }
        let dry = drive(&terrain, &course, "RING", &cars);
        let (wet, dry) = (field[0].log.laps[1], dry[0].log.laps[1]);
        println!("the flying lap {wet:.1} s in the rain, {dry:.1} s dry");
        assert!(wet > dry * 1.05, "{wet} {dry}");
    }

    /// The chassis called `name` in the built-in catalogue.
    fn chassis(name: &str) -> usize {
        (crate::catalogue::builtin().chassis.iter())
            .position(|chassis| chassis.name == name)
            .unwrap()
    }

    /// The car with the least lock laps the ring, whose hairpins are tighter than it turns on
    /// the route's own line.
    #[test]
    fn a_car_with_little_lock_laps_the_ring() {
        let catalogue = crate::catalogue::builtin();
        let (name, setup) = (catalogue.trims.iter())
            .map(|trim| {
                let setup = CarSetup::of_trim(&catalogue, &trim.id).expect("a trim makes a car");
                (trim.name.clone(), setup)
            })
            .min_by(|(_, a), (_, b)| Turns::of(a).tightest.total_cmp(&Turns::of(b).tightest))
            .unwrap();
        laps(&name, setup, 0.96);
    }

    /// The path of each of the user's sprints passes every spot of its grid, round corners
    /// too: cars it doesn't would all be at its beginning, blind to each other.
    #[test]
    fn a_sprints_path_passes_its_whole_grid() {
        let terrain = with_obstacles();
        let half_width = widest(&crate::catalogue::builtin());
        for route in user_routes(&terrain).iter().filter(|route| !route.looped) {
            let course = Course::new(route, 1);
            let path = Path::new(&course, &terrain, half_width);
            let mut last = f32::INFINITY;
            for spot in &course.grid {
                let forward = spot.forward();
                let (s, off) = path.nearest_facing(spot.at, forward);
                let name = &route.name;
                assert!(off < path.width(s) / 2.0 + ON_ROAD, "{name}: {off} m off");
                assert!(s < last + 1.0, "{name}: {s} m along behind {last}");
                assert!(s > path.first + 5.0, "{name}: {s} m along is its beginning");
                last = s;
            }
        }
    }

    /// Through a motorway's long bends at speed a car keeps to its line, though its tires run
    /// wider than its wheels point.
    #[test]
    fn a_bot_keeps_to_its_line_at_speed() {
        let terrain = with_obstacles();
        let course = user_course(&terrain, "Autobahn Kurz", 1);
        let car = [("Harlow".to_string(), factory("Harlow"), 1.0)];
        let field = drive_route(&terrain, &course, "Autobahn Kurz", &car);
        let (squares, steps, most) = field[0].log.strays;
        let mean = (squares / f64::from(steps)).sqrt();
        println!("strays {mean:.2} m, {most:.2} m at most");
        assert!(mean < 0.38 && most < 1.2, "{mean} m, {most} m at most");
    }

    /// A sprint that finishes just before the map's edge ends short of the barricade there:
    /// nobody drives into it.
    #[test]
    fn a_run_out_ends_short_of_the_maps_edge() {
        let terrain = with_obstacles();
        let course = user_course(&terrain, "Autobahn Lang", 1);
        let path = Path::new(&course, &terrain, widest(&crate::catalogue::builtin()));
        let end = path.points[path.points.len() - 1];
        let nearest = (terrain.edge_barricades().iter())
            .map(|b| b.at.distance(end))
            .fold(f32::INFINITY, f32::min);
        let after = path.left(path.length);
        println!("ends {after:.1} m past the finish, {nearest:.1} m from the barricade");
        assert!(after > 5.0, "{after} m past the finish");
        assert!(nearest > 2.5, "{nearest} m from the barricade");
        let crossed = (path.points.windows(2)).any(|pair| {
            (terrain.edge_barricades().iter()).any(|b| {
                let side = |p: Vec2| (p - b.at).dot(b.out);
                pair[0].distance(b.at) < b.width && side(pair[0]) * side(pair[1]) < 0.0
            })
        });
        assert!(!crossed, "through a barricade");
    }

    /// Eight different cars on the grid of `course`, from the slowest to the quickest, or the
    /// quickest on pole.
    fn grid_of_eight(terrain: &Terrain, course: &Course, quickest_first: bool) -> Vec<Racer> {
        let cars = [
            "Vireo", "Bothy", "Tessel", "Aldine", "Linnet", "Corwin", "Harlow", "Merrow",
        ];
        (0..cars.len())
            .map(|slot| {
                let car = if quickest_first {
                    cars.len() - 1 - slot
                } else {
                    slot
                };
                let skill = 0.82 + 0.02 * car as f32;
                Racer::on_grid(terrain, course, factory(cars[car]), slot, skill)
            })
            .collect()
    }

    /// Eight leave a grid on a narrow on-ramp, with a barrier across the road beside it:
    /// they squeeze by each other without driving into it or getting stuck.
    #[test]
    fn eight_leave_a_grid_on_a_ramp() {
        let terrain = with_obstacles();
        let course = user_course(&terrain, "Autobahn Kurz", 1);
        let mut field = grid_of_eight(&terrain, &course, false);
        let settings = (true, true);
        let terrain = with_barriers(&terrain, &course);
        race_field(&terrain, &course, &mut field, settings, 60.0, |_, field| {
            (field.iter()).all(|r| r.progress(&course) > 600.0)
        });
        for racer in &field {
            let trouble = (racer.log.touched, racer.brain.stuck, racer.rescues);
            assert_eq!(trouble, (0, 0, 0), "slot {}: {:?}", racer.slot, racer.log);
        }
    }

    /// Eight finish a sprint that ends just before the map's edge: those in pull up beside
    /// each other short of the barricade, and the others still get over the line.
    #[test]
    fn eight_finish_just_before_the_maps_edge() {
        let terrain = with_obstacles();
        let whole = user_course(&terrain, "Autobahn Lang", 1);
        // (Its last few hundred metres, from a grid on the way.)
        let path = Path::new(&whole, &terrain, 1.0);
        let mut text = "race 0 0 0 The end\nroute sprint The end\n".to_string();
        for row in 0..4 {
            let (p, way, side) = path.frame(path.length - 620.0 - 10.0 * row as f32);
            let heading = maths::atan2(way.x, -way.y).to_degrees().rem_euclid(360.0);
            for across in [-2.0, 2.0] {
                let p = p + side * across;
                text += &format!("  grid {:.1} {:.1} {heading:.0}\n", p.x, p.y);
            }
        }
        for before in [600.0, 300.0, 0.0] {
            let p = path.point(path.length - before);
            text += &format!("  {:.1} {:.1}\n", p.x, p.y);
        }
        let mut events = crate::events::parse(&text).unwrap();
        crate::events::resolve(&mut events, &terrain).unwrap();
        let course = Course::new(&events[0].routes[0], 1);
        let mut field = grid_of_eight(&terrain, &course, true);
        let settings = (true, true);
        let terrain = with_barriers(&terrain, &course);
        race_field(
            &terrain,
            &course,
            &mut field,
            settings,
            120.0,
            |_, field| (field.iter()).all(|r| r.passed == course.total()),
        );
        for racer in &field {
            println!("slot {}: {:.1} s", racer.slot, racer.passed_at);
            let trouble = (racer.log.touched, racer.brain.stuck, racer.rescues);
            assert_eq!(trouble, (0, 0, 0), "slot {}: {:?}", racer.slot, racer.log);
        }
    }

    /// Every factory car (trim) round the ring at easy's and medium's skill and one over
    /// hard's (prints their laps).
    #[test]
    #[ignore]
    fn every_car_laps_the_ring() {
        let catalogue = crate::catalogue::builtin();
        let mut failed = Vec::new();
        for trim in &catalogue.trims {
            let setup = CarSetup::of_trim(&catalogue, &trim.id).expect("a trim makes a car");
            for skill in [0.78, 0.88, 1.0] {
                let name = format!("{} at skill {skill}", trim.name);
                let drive = || laps(&name, setup.clone(), skill);
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(drive)).is_err() {
                    failed.push(name);
                }
            }
        }
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    /// The user's own routes in the repo's events list (the embedded copy), resolved along
    /// the roads as the server does.
    fn user_routes(terrain: &Terrain) -> Vec<crate::events::race::Route> {
        let mut events = crate::events::parse(crate::events::LIST).unwrap();
        events.retain(|event| !event.routes.is_empty());
        crate::events::resolve(&mut events, terrain).unwrap();
        events.into_iter().flat_map(|event| event.routes).collect()
    }

    /// The user's route called `name`, driven so many laps (a sprint once).
    pub(super) fn user_course(terrain: &Terrain, name: &str, laps: u8) -> Course {
        let routes = user_routes(terrain);
        let route = (routes.iter().find(|route| route.name == name))
            .unwrap_or_else(|| panic!("no route {name}"));
        Course::new(route, laps)
    }

    /// How long a race's driver takes for `course` alone in `setup` (s).
    pub(super) fn raced_alone(
        terrain: &Terrain,
        course: &Course,
        setup: CarSetup,
        skill: f32,
        climate: Option<crate::weather::Climate>,
    ) -> f32 {
        let cars = [("the racer".to_string(), setup, skill)];
        let field = drive_in(terrain, course, "alone", &cars, climate);
        field[0].log.laps.iter().sum()
    }

    /// `cars` (a name, the car, the skill) from `course`'s grid (in that order from pole)
    /// to the finish, as the server races them (resets and collisions on): prints each
    /// one's laps, its side's closest approach to the road's edge (negative: over it; at
    /// hairpins tighter than its lock turns apart), the steps its middle was off the road's
    /// surface and those it was past the ground the line may use (the road's verges,
    /// `Path::ground`), where it first touched a house, tree, fence or barrier, how often
    /// it got stuck and R called the helicopter, and when the racers touched each other.
    /// Gives the field back as it finished.
    fn drive(
        terrain: &Terrain,
        course: &Course,
        route: &str,
        cars: &[(String, CarSetup, f32)],
    ) -> Vec<Racer> {
        drive_in(terrain, course, route, cars, None)
    }

    /// `drive` in `climate` (none: the reference conditions).
    fn drive_in(
        terrain: &Terrain,
        course: &Course,
        route: &str,
        cars: &[(String, CarSetup, f32)],
        climate: Option<crate::weather::Climate>,
    ) -> Vec<Racer> {
        let mut field: Vec<Racer> = (cars.iter().enumerate())
            .map(|(slot, (_, setup, skill))| {
                Racer::on_grid_in(terrain, course, setup.clone(), slot, *skill, climate)
            })
            .collect();
        let most = COUNTDOWN as f32 + 60.0 + course.length() * f32::from(course.laps) / 8.0;
        let total = course.total();
        // (The racing lines as the server builds them, without the barriers; the cars meet
        // them.)
        let among = with_barriers(terrain, course);
        // (Out of time, it's over too: the laps say who didn't finish.)
        let resets = std::env::var("AI_RESETS").as_deref() != Ok("0");
        let raced = race_field(
            &among,
            course,
            &mut field,
            (resets, true),
            most,
            |time, r| r.iter().all(|r| r.passed >= total) || time > most - 1.0,
        );
        for ((name, ..), racer) in cars.iter().zip(&field) {
            let log = &racer.log;
            let laps: Vec<String> = log.laps.iter().map(|t| format!("{t:.1}")).collect();
            let half = racer.car.setup.hull.half.x;
            let hairpin = if log.hairpin.0.is_finite() {
                format!(
                    " ({:.2} m at hairpins, at {})",
                    -(log.hairpin.0 + half),
                    log.hairpin.1
                )
            } else {
                String::new()
            };
            println!(
                "{route} ({:.0} m): {name}: {} s, its side {:.2} m inside the road's edge at the \
                 closest (at {}){hairpin}, {} steps with its middle off the road's surface, {} \
                 past the ground the line may use (first {:?}; {} at hairpins), {} steps \
                 touching (first {:?}), stuck {} ({:?}), rescues {}",
                course.length(),
                laps.join(" / "),
                -(log.widest.0 + half),
                log.widest.1,
                log.unpaved,
                log.off_road,
                log.off_road_at,
                log.off_at_hairpins,
                log.touched,
                log.touched_at,
                racer.brain.stuck,
                log.stuck,
                racer.rescues,
            );
            if !log.cuts.is_empty() || log.stood > 3.0 {
                println!(
                    "{route}: {name}: stood {:.1} s at most (at {}), crashes that cut its engine: {}",
                    log.stood,
                    log.stood_at,
                    if log.cuts.is_empty() {
                        "none".to_string()
                    } else {
                        let cuts: Vec<String> = log.cuts.iter().map(Cut::to_string).collect();
                        cuts.join("; ")
                    },
                );
            }
        }
        if cars.len() > 1 {
            println!("{route}: {} overtakes", raced.overtakes);
        }
        if !raced.contacts.is_empty() {
            // Each run of contacts (steps less than 0.5 s apart): when it began, how long.
            let mut runs: Vec<(f32, f32)> = Vec::new();
            for &(.., t) in &raced.contacts {
                match runs.last_mut() {
                    Some((from, to)) if t - (*from + *to) < 0.5 => *to = t - *from,
                    _ => runs.push((t, 0.0)),
                }
            }
            let runs: Vec<String> = (runs.iter())
                .map(|(t, d)| format!("{t:.1} s ({d:.1} s)"))
                .collect();
            println!("{route}: the racers touched at {}", runs.join(", "));
        }
        field
    }

    /// `drive`, and each finishes (so it passed every gate, every lap) without touching
    /// anything, getting stuck or calling the helicopter, its middle never past the ground
    /// the line may use (the road and its verges) but at such hairpins.
    fn drive_route(
        terrain: &Terrain,
        course: &Course,
        route: &str,
        cars: &[(String, CarSetup, f32)],
    ) -> Vec<Racer> {
        let field = drive(terrain, course, route, cars);
        for ((name, ..), racer) in cars.iter().zip(&field) {
            assert_eq!(
                racer.log.touched, 0,
                "{route}: {name} touched: {:?}",
                racer.log
            );
            assert_eq!(
                racer.log.off_road, 0,
                "{route}: {name} off the ground it may use: {:?}",
                racer.log
            );
            assert_eq!(
                racer.log.laps.len(),
                usize::from(course.laps),
                "{route}: {name}'s laps: {:?}",
                racer.log
            );
            assert_eq!(
                (racer.brain.stuck, racer.rescues),
                (0, 0),
                "{route}: {name} got stuck or was rescued: {:?}",
                racer.log
            );
        }
        field
    }

    /// Measuring: the cars named in `AI_CARS` (chassis names, comma-separated; the hatch
    /// and the roadster without) at skill `AI_SKILL` (0.96 without), each alone, on the
    /// user's routes whose names contain one of `AI_ROUTES` (comma-separated; all
    /// without, `RING` for the test ring): prints each line's build time (and the line's
    /// kept on the road), what a reference car takes on both, how each car went, and a
    /// summary line each; nothing is asserted. `AI_CUT=0` drives the line kept on the
    /// road (the before of a change to the cuts); `AI_DRIVE=0` only builds the lines;
    /// `AI_LINE=1` prints where each cut begins, `AI_AT=x,z` the line's points near a
    /// place, `AI_TRACE=from,to` (s) the first car (or those of `AI_WHO=slot,slot`) four
    /// times a second; `AI_TOGETHER=1` races the cars against each other instead (the slower
    /// drivers in front; no more than the grid has spots), `AI_RESETS=0` without rescues.
    #[test]
    #[ignore]
    fn measure_routes() {
        let terrain = with_obstacles();
        let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
        let wanted = var("AI_ROUTES", "");
        let wanted: Vec<&str> = wanted.split(',').filter(|w| !w.is_empty()).collect();
        let cars = var("AI_CARS", "Vireo,Merrow");
        let skill: f32 = var("AI_SKILL", "0.96").parse().unwrap();
        let half_width = widest(&crate::catalogue::builtin());
        let mut courses: Vec<(String, Course)> = (user_routes(&terrain).iter())
            .map(|route| (route.name.clone(), Course::new(route, 2)))
            .collect();
        courses.push(("RING".into(), ring(&terrain)));
        let mut summary = Vec::new();
        for (name, course) in &courses {
            if !wanted.is_empty() && !wanted.iter().any(|w| name.contains(w)) {
                continue;
            }
            let started = std::time::Instant::now();
            let path = Path::new(course, &terrain, half_width);
            let built = started.elapsed().as_secs_f64() * 1e3;
            let started = std::time::Instant::now();
            let road = Path::on_the_road(course, &terrain, half_width);
            let road_built = started.elapsed().as_secs_f64() * 1e3;
            let lap = reckoned;
            let over = |path: &Path| {
                let outs = (path.edges.iter()).map(|&(right, left)| right.max(-left));
                (
                    outs.clone().filter(|&out| out > 0.0).count(),
                    outs.fold(f32::NEG_INFINITY, f32::max),
                )
            };
            let verges = (path.ground.iter().zip(&path.edges))
                .filter(|(ground, edges)| ground.0 < edges.0 - 1.0 || ground.1 > edges.1 + 1.0)
                .count();
            println!(
                "{name}: {} points built in {built:.1} ms ({road_built:.1} ms on the road); \
                 {verges} with a verge; the reference car {:.1} s ({:.1} s on the road); the \
                 line's middle past the road's edge at {} points, {:.2} m at most ({:?} on the road)",
                path.points.len(),
                lap(&path),
                lap(&road),
                over(&path).0,
                over(&path).1,
                over(&road),
            );
            if std::env::var("AI_LINE").is_ok() {
                // Where the line leaves the road: the first point of each cut.
                let mut was = false;
                for (i, &(right, left)) in path.edges.iter().enumerate() {
                    let out = right.max(-left);
                    if out > 0.0 && !was {
                        let p = path.points[i];
                        println!(
                            "  a cut from {:.0} m along at ({:.0}, {:.0})",
                            path.first + i as f32 * path.step,
                            p.x,
                            p.y
                        );
                    }
                    was = out > 0.0;
                }
            }
            if let Ok(at) = std::env::var("AI_AT") {
                // The line near a place (`x,z`): each point within 40 m.
                let at: Vec<f32> = at.split(',').map(|v| v.parse().unwrap()).collect();
                let at = Vec2::new(at[0], at[1]);
                let v = speeds(
                    &path.curvature,
                    &path.going,
                    (path.looped, false),
                    REFERENCE,
                    REFERENCE_POWER,
                );
                for (i, &p) in path.points.iter().enumerate() {
                    if p.distance(at) > 40.0 {
                        continue;
                    }
                    let near = (terrain.obstacles.near(p, 6.0))
                        .map(|o| {
                            let axis = Vec2::from_angle(o.angle);
                            let d = p - o.center;
                            let local = Vec2::new(d.dot(axis), d.dot(Vec2::new(-axis.y, axis.x)));
                            (local.abs() - o.half).max(Vec2::ZERO).length()
                        })
                        .fold(f32::INFINITY, f32::min);
                    for b in course.barriers.iter().filter(|b| b.at.distance(p) < 12.0) {
                        println!(
                            "  a barrier at {} across {}, {:.1} m wide",
                            b.at, b.out, b.width
                        );
                    }
                    println!(
                        "  {i} ({:.1}, {:.1}) road {:.1} (line on the road ({:.1}, {:.1})) k {:.3} edges ({:.1}, {:.1}) ground ({:.1}, {:.1}) walls ({:.1}, {:.1}) hold {:.2} most {:.0} v {:.1} nearest {near:.1}",
                        p.x,
                        p.y,
                        path.widths[i],
                        road.points[i].x,
                        road.points[i].y,
                        path.curvature[i],
                        path.edges[i].0,
                        path.edges[i].1,
                        path.ground[i].0,
                        path.ground[i].1,
                        path.clear[i].0,
                        path.clear[i].1,
                        path.going.hold[i],
                        path.going.most[i].min(99.0),
                        v[i],
                    );
                }
            }
            if std::env::var("AI_DRIVE").is_ok_and(|v| v == "0") {
                continue;
            }
            if std::env::var("AI_TOGETHER").is_ok() {
                // One race of them all, the slowest drivers in front (each 0.02 of skill
                // less than the one behind, the last at `AI_SKILL`).
                // (No more than the grid has spots, as in the game.)
                let count = cars.split(',').count().min(course.spots());
                let entries: Vec<(String, CarSetup, f32)> =
                    (cars.split(',').take(count).enumerate())
                        .map(|(i, car)| {
                            let skill = skill - 0.02 * (count - 1 - i) as f32;
                            (format!("{car} at {skill:.2}"), factory(car), skill)
                        })
                        .collect();
                let drive = || drive(&terrain, course, name, &entries);
                let line = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(drive)) {
                    Ok(field) => format!(
                        "| {name} | {count} together | finished {} (times {}) | touched {} | stuck {} | rescues {} | past the ground {} | engines cut {} | stood {:.0} s at most |",
                        field.iter().filter(|r| r.passed >= course.total()).count(),
                        (field.iter())
                            .map(|r| format!("{:.1}", r.log.laps.iter().sum::<f32>()))
                            .collect::<Vec<_>>()
                            .join(" "),
                        field.iter().map(|r| r.log.touched).sum::<u32>(),
                        field.iter().map(|r| r.brain.stuck).sum::<u32>(),
                        field.iter().map(|r| r.rescues).sum::<u32>(),
                        field.iter().map(|r| r.log.off_road).sum::<u32>(),
                        field.iter().map(|r| r.log.cuts.len()).sum::<usize>(),
                        field.iter().map(|r| r.log.stood).fold(0.0, f32::max),
                    ),
                    Err(_) => format!("| {name} | {count} together | DID NOT FINISH |"),
                };
                summary.push(line);
                continue;
            }
            for car in cars.split(',') {
                let entry = [(car.to_string(), factory(car), skill)];
                let drive = || drive(&terrain, course, name, &entry);
                let line = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(drive)) {
                    Ok(field) => {
                        let (r, log) = (&field[0], &field[0].log);
                        let laps: Vec<String> =
                            log.laps.iter().map(|t| format!("{t:.1}")).collect();
                        format!(
                            "| {name} | {car} | {} | unpaved {} | off {} (+{} hairpin) | touched {} | stuck {} | rescues {} | strays {:.2} m, {:.2} at most |",
                            laps.join(" / "),
                            log.unpaved,
                            log.off_road,
                            log.off_at_hairpins,
                            log.touched,
                            r.brain.stuck,
                            r.rescues,
                            (log.strays.0 / f64::from(log.strays.1.max(1))).sqrt(),
                            log.strays.2
                        )
                    }
                    Err(_) => format!("| {name} | {car} | DID NOT FINISH |"),
                };
                summary.push(line);
            }
        }
        println!("SUMMARY (skill {skill}, line build as above)");
        for line in summary {
            println!("{line}");
        }
    }

    /// Two bots in different cars (the hatch, the roadster) at hard on one of the user's
    /// routes: a sprint to the finish, a loop two laps.
    fn two_bots_on(name: &str) {
        let terrain = with_obstacles();
        let course = user_course(&terrain, name, 2);
        let cars = [
            ("Vireo B16".to_string(), factory("Vireo"), 0.96),
            ("Merrow R80".to_string(), factory("Merrow"), 0.96),
        ];
        drive_route(&terrain, &course, name, &cars);
    }

    #[test]
    fn ai_drivers_climb_the_wasserhaeusle_hillclimb() {
        two_bots_on("Wasserhäusle Hillclimb");
    }

    #[test]
    fn ai_drivers_lap_the_grubenholz_schleife() {
        two_bots_on("Grubenholz-Schleife");
    }

    #[test]
    fn ai_drivers_lap_the_geracher_dorfrunde() {
        two_bots_on("Geracher Dorfrunde");
    }

    /// Every chassis with each of its engines (not each trim: no automatic, all-wheel drive
    /// or drift ones) at easy's and medium's skill and one over hard's, alone on each of the
    /// user's routes (prints how each went).
    #[test]
    #[ignore]
    fn every_car_drives_the_users_routes() {
        let terrain = with_obstacles();
        let mut failed = Vec::new();
        for route in user_routes(&terrain) {
            let course = Course::new(&route, 2);
            for (index, chassis) in crate::catalogue::builtin().chassis.iter().enumerate() {
                for (option, engine) in chassis.engines.iter().enumerate() {
                    for skill in [0.78, 0.88, 1.0] {
                        let name = format!("{} {engine} at skill {skill}", chassis.name);
                        let car = (name.clone(), CarSetup::factory(index, option), skill);
                        let drive = || drive_route(&terrain, &course, &route.name, &[car]);
                        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(drive)).is_err() {
                            failed.push(format!("{}: {name}", route.name));
                        }
                    }
                }
            }
        }
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    use crate::heli::rescue::Rescue;

    /// A racer in `field`: its car, brain and rescue (as the server's `Shadow` has them),
    /// the gates it passed and when it passed the last.
    struct Racer {
        car: Car,
        brain: Brain,
        rescue: crate::heli::rescue::Rescue,
        slot: usize,
        passed: usize,
        passed_at: f32,
        /// Times R called the helicopter.
        rescues: u32,
        /// Nobody at the wheel (a player standing in neutral): not driven.
        parked: bool,
        /// How it went (laps, the road's edge, touches) until it finished, as `race_field`
        /// saw it.
        log: Log,
    }

    /// How a racer of `race_field` went: each lap's time (s; the first from the green
    /// light; a sprint's one is the whole way), the farthest its middle was past the road's
    /// half width (m; negative: always inside by that much) and where, and the steps its
    /// body touched a house, tree or fence in (not while carried), where and when it first
    /// did.
    #[derive(Debug)]
    struct Log {
        /// How far it strays from the offset it means to drive at, over 20 m/s: squares
        /// summed (m²), over so many steps, at most (m).
        strays: (f64, u32, f32),
        laps: Vec<f32>,
        green: Option<f32>,
        lap_start: f32,
        on_line: bool,
        widest: (f32, Vec2),
        /// The same at hairpins tighter than its lock turns.
        hairpin: (f32, Vec2),
        /// Steps its middle was off the ground the line may use (the road and its verges,
        /// `Path::ground`; not at such hairpins), where it first was, and steps it was at
        /// hairpins (or still off since one: going wide there runs on until it's back).
        off_road: u32,
        off_road_at: Option<(Vec2, f32)>,
        off_at_hairpins: u32,
        wide_from_hairpin: bool,
        /// Steps its middle was off the road's surface (on a verge, or beyond).
        unpaved: u32,
        /// Where and when it got stuck.
        stuck: Vec<(Vec2, f32)>,
        touched: u32,
        touched_at: Option<(Vec2, f32)>,
        /// The longest it stood (s, on the course, after the green), and where; and how long
        /// it has now.
        stood: f32,
        stood_at: Vec2,
        standing: f32,
        /// The crashes that switched its engine off.
        cuts: Vec<Cut>,
    }

    /// A crash that switched a racer's engine off: where and when (s), how long until the
    /// engine ran again and until the car was under way (`UNDER_WAY`, m/s, forwards), and
    /// the times another car hit it meanwhile.
    #[derive(Clone, Copy, Debug)]
    struct Cut {
        at: Vec2,
        time: f32,
        ran: Option<f32>,
        under_way: Option<f32>,
        hits: u32,
        hit_at: f32,
    }

    const UNDER_WAY: f32 = 5.0;

    impl std::fmt::Display for Cut {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            let after = |t: Option<f32>| t.map_or("never".into(), |t| format!("{t:.1} s"));
            write!(
                f,
                "at {:.1} s at {}, ran after {}, under way after {}, hit {} times meanwhile",
                self.time,
                self.at,
                after(self.ran),
                after(self.under_way),
                self.hits
            )
        }
    }

    impl Default for Log {
        fn default() -> Self {
            Self {
                strays: (0.0, 0, 0.0),
                laps: Vec::new(),
                green: None,
                lap_start: 0.0,
                on_line: false,
                widest: (f32::NEG_INFINITY, Vec2::ZERO),
                hairpin: (f32::NEG_INFINITY, Vec2::ZERO),
                off_road: 0,
                off_road_at: None,
                off_at_hairpins: 0,
                wide_from_hairpin: false,
                unpaved: 0,
                stuck: Vec::new(),
                touched: 0,
                touched_at: None,
                stood: 0.0,
                stood_at: Vec2::ZERO,
                standing: 0.0,
                cuts: Vec::new(),
            }
        }
    }

    impl Log {
        /// Takes in `car` after a step (`time` s in), unless `rescue` carries it.
        fn watch(
            &mut self,
            terrain: &Terrain,
            course: &Course,
            racer: (&Car, &Brain, &Rescue),
            time: f32,
        ) {
            let (car, brain, rescue) = racer;
            if brain.stuck as usize > self.stuck.len() {
                self.stuck.push((car.body.position.xz(), time));
            }
            if car.forward_speed() > 20.0
                && !rescue.has_car()
                && brain.recovery.is_none()
                && let Some(s) = brain.along()
            {
                let off =
                    (brain.off_left(&brain.path, s, car.body.position.xz()) - brain.offset).abs();
                self.strays.0 += f64::from(off * off);
                self.strays.1 += 1;
                self.strays.2 = self.strays.2.max(off);
            }
            if self.green.is_none() && car.hold <= 0.0 {
                self.green = Some(time);
                self.lap_start = time;
            }
            let p = car.body.position;
            // (Its engine off by a crash: a new one once it ran since the last.)
            let last = self.cuts.last_mut();
            if car.impact.cut && last.as_ref().is_none_or(|cut| cut.ran.is_some()) {
                self.cuts.push(Cut {
                    at: p.xz(),
                    time,
                    ran: None,
                    under_way: None,
                    hits: 0,
                    hit_at: f32::NEG_INFINITY,
                });
            } else if let Some(cut) = last
                && car.drivetrain.running
            {
                cut.ran.get_or_insert(time - cut.time);
                if car.forward_speed() > UNDER_WAY {
                    cut.under_way.get_or_insert(time - cut.time);
                }
            }
            if rescue.has_car() {
                self.standing = 0.0;
                return;
            }
            if self.green.is_some() && car.body.velocity.length() < STANDING {
                self.standing += STEP;
                if self.standing > self.stood {
                    (self.stood, self.stood_at) = (self.standing, p.xz());
                }
            } else {
                self.standing = 0.0;
            }
            let mut contacts = Vec::new();
            let hull = car.setup.hull.placed(p, car.body.rotation);
            terrain.obstacles.contacts(&hull, &mut contacts);
            if !contacts.is_empty() {
                self.touched += 1;
                self.touched_at.get_or_insert((p.xz(), time));
            }
            // Near a bend tighter than its lock turns, kept apart.
            let setup = &car.setup;
            let tightest = Turns::of(setup).tightest;
            let path = &brain.path;
            let s = brain.along().unwrap_or(0.0);
            let hairpin = (-HAIRPIN_NEAR..=HAIRPIN_NEAR).any(|j| {
                let k = path.value(&path.curvature, s + j as f32 * SPACING);
                k.abs() > HAIRPIN_SHARE * tightest
            });
            // Its middle off the road's surface (a junction's paving counts as road), and
            // then past the ground the line may use, where it is along the line.
            let unpaved = !paved(terrain.ground(p.x, p.z, p.y).surface);
            self.unpaved += u32::from(unpaved);
            let (point, _, side) = path.frame(s);
            let left = (p.xz() - point).dot(side);
            let (ground_right, ground_left) = path.ground_at(s);
            let off = unpaved && !(ground_right..=ground_left).contains(&left);
            self.wide_from_hairpin = off && (hairpin || self.wide_from_hairpin);
            if off {
                if self.wide_from_hairpin {
                    self.off_at_hairpins += 1;
                } else {
                    self.off_road += 1;
                    self.off_road_at.get_or_insert((p.xz(), time));
                }
            }
            // The road's edge: the course's own line and widths, once on it (the grid can
            // be beside it).
            let Some((along, _, off)) = course.nearest(p.xz(), 0.0, course.length()) else {
                return;
            };
            self.on_line |= off < 3.0;
            let half = course.point(along).2 / 2.0;
            // (A sprint's line ends at its first checkpoint: from the grid on a road into it,
            // a car is beyond it, not off it.)
            if !self.on_line || !(course.looped || along > 0.5) {
                return;
            }
            let widest = if hairpin {
                &mut self.hairpin
            } else {
                &mut self.widest
            };
            if off - half > widest.0 {
                *widest = (off - half, p.xz());
            }
        }
    }

    /// A bend tighter than this share of the tightest the lock turns, within this many
    /// points of the path, is a hairpin (where going wide is no fault of the AI's).
    const HAIRPIN_SHARE: f32 = 0.8;
    const HAIRPIN_NEAR: i32 = 10;

    impl Racer {
        /// The car built as `setup` on its grid `slot` of `course`, held for the countdown,
        /// at `skill`.
        fn on_grid(
            terrain: &Terrain,
            course: &Course,
            setup: CarSetup,
            slot: usize,
            skill: f32,
        ) -> Self {
            Self::on_grid_in(terrain, course, setup, slot, skill, None)
        }

        /// `on_grid` in `climate` (none: the reference conditions).
        fn on_grid_in(
            terrain: &Terrain,
            course: &Course,
            setup: CarSetup,
            slot: usize,
            skill: f32,
            climate: Option<crate::weather::Climate>,
        ) -> Self {
            let (at, yaw) = course.grid(slot);
            let mut car = Car::spawn_at(setup, terrain, at.x, at.y, yaw);
            if let Some(climate) = climate {
                car.into_climate(climate, true);
            }
            car.drivetrain.neutral();
            car.parking_brake = false;
            car.hold = COUNTDOWN as f32;
            Brain::prepare(&mut car);
            let half_width = widest(&crate::catalogue::builtin());
            // (`AI_CUT=0`: the line on the road, to measure the cuts against.)
            let path = Arc::new(if std::env::var("AI_CUT").is_ok_and(|v| v == "0") {
                Path::on_the_road(course, terrain, half_width)
            } else {
                Path::new(course, terrain, half_width)
            });
            let wet = climate.map_or(0.0, |climate| climate.now().1);
            let barriers = crate::events::race::barrier_obstacles(&course.barriers, terrain);
            let path = path.for_car(Turns::of(&car.setup), terrain, &barriers);
            let brain = Brain::new(path, &car.setup, skill, 0.3, wet);
            Self {
                car,
                brain,
                rescue: Default::default(),
                slot,
                passed: 0,
                passed_at: 0.0,
                rescues: 0,
                parked: false,
                log: Log::default(),
            }
        }

        /// How far round it is (m, counting laps), by the gates it passed and where it is
        /// past the last.
        fn progress(&self, course: &Course) -> f32 {
            let gates = course.gates.len();
            let laps = (self.passed / gates) as f32;
            let mut s = self.brain.along().unwrap_or(0.0).min(course.length());
            // (Before the lap's first gate, just short of the line is behind it.)
            if self.passed.is_multiple_of(gates) && s > course.length() / 2.0 {
                s -= course.length();
            }
            laps * course.length() + s
        }
    }

    /// What happened as `field` raced: the contacts between racers (pairs of slots), how
    /// often one went past another after the green (by their progress, a few metres
    /// either way), and how long it took (s).
    #[derive(Debug, Default)]
    struct Raced {
        contacts: Vec<(usize, usize, f32)>,
        overtakes: u32,
        time: f32,
        thought: std::time::Duration,
        thinks: u32,
    }

    /// Races `field` round `course` (resets as `resets` says, cars colliding as `collide`
    /// says) until `done` says so or `most` seconds pass (a failure), stepping it as the
    /// server does: each brain thinks, R calls the rescue (to the last gate passed), the
    /// cars are stepped (in each other's air, if they collide), meet, the rescues fly;
    /// gates judged as the server does.
    fn race_field(
        terrain: &Terrain,
        course: &Course,
        field: &mut [Racer],
        (resets, collide): (bool, bool),
        most: f32,
        mut done: impl FnMut(f32, &[Racer]) -> bool,
    ) -> Raced {
        use crate::heli::rescue::fly;
        let mut raced = Raced::default();
        let mut step = 0u64;
        let mut ahead_of = vec![vec![None; field.len()]; field.len()];
        while !done(raced.time, field) {
            let all: Vec<Other> = (field.iter())
                .map(|r| Other::of(&r.car.body, &r.car.setup.hull))
                .collect();
            let mut inputs = Vec::new();
            for (i, racer) in field.iter_mut().enumerate() {
                if racer.parked {
                    inputs.push(DriverInput::for_car(&racer.car));
                    continue;
                }
                Brain::prepare(&mut racer.car);
                let others: Vec<Other> = (all.iter().enumerate())
                    .filter(|&(j, _)| j != i && collide)
                    .map(|(_, o)| *o)
                    .collect();
                let sense = Sense {
                    others: &others,
                    traffic: &[],
                    resets,
                    taken: racer.rescue.has_car(),
                    now: 0.0,
                    terrain: None,
                };
                let thinking = std::time::Instant::now();
                inputs.push(racer.brain.think(&racer.car, &sense));
                raced.thought += thinking.elapsed();
                raced.thinks += 1;
            }
            let befores: Vec<Vec2> = field.iter().map(|r| r.car.body.position.xz()).collect();
            let bodies: Vec<_> = (field.iter())
                .map(|r| (r.car.body.clone(), r.car.setup.hull))
                .collect();
            for (i, (racer, input)) in field.iter_mut().zip(inputs).enumerate() {
                if racer.car.pressed(&input).any(Button::Reset) && !racer.rescue.busy() {
                    let rule = if resets {
                        let (p, yaw) = course.reset_spot(racer.passed, racer.slot);
                        ResetRule::Spot(p, yaw)
                    } else {
                        ResetRule::Never
                    };
                    racer.rescue.press(rule, &racer.car, terrain, step);
                    racer.rescues += u32::from(racer.rescue.has_car());
                }
                let input = DriverInput {
                    away: racer.rescue.has_car(),
                    ..input
                };
                racer.car.drive(&input, STEP);
                let air = if collide && !input.away {
                    let others = (bodies.iter().enumerate())
                        .filter(|&(j, _)| j != i)
                        .map(|(_, (body, hull))| (body, hull));
                    crate::sim::slipstream::air((&racer.car.body, &racer.car.setup.hull), others)
                } else {
                    crate::sim::Air::CLEAR
                };
                crate::sim::step_car_in(&mut racer.car, terrain, None, air, STEP);
            }
            if collide {
                for i in 0..field.len() {
                    for j in i + 1..field.len() {
                        let (a, b) = field.split_at_mut(j);
                        let (a, b) = (&mut a[i].car, &mut b[0].car);
                        if crate::sim::collide_cars(a, b, STEP) {
                            raced.contacts.push((i, j, raced.time));
                            for racer in [i, j] {
                                if let Some(cut) = field[racer].log.cuts.last_mut()
                                    && cut.under_way.is_none()
                                {
                                    // (A hit is a run of touches.)
                                    cut.hits += u32::from(raced.time - cut.hit_at > 0.5);
                                    cut.hit_at = raced.time;
                                }
                            }
                        }
                    }
                }
            }
            raced.time += STEP;
            step += 1;
            if let Ok(span) = std::env::var("AI_TRACE") {
                // (`AI_TRACE=from,to`: the first racer, or the slots in `AI_WHO`, four times a
                // second in that time.)
                let span: Vec<f32> = span.split(',').map(|v| v.parse().unwrap()).collect();
                let who = std::env::var("AI_WHO").unwrap_or_else(|_| "0".into());
                let traced = raced.time >= span[0] && raced.time < span[1];
                for r in (who.split(','))
                    .map(|slot| &field[slot.parse::<usize>().unwrap()])
                    .filter(|_| traced && step.is_multiple_of(30))
                {
                    let p = r.car.body.position;
                    let path = &r.brain.path;
                    let along = r.brain.along().unwrap_or(0.0);
                    let (point, _, side) = path.frame(along);
                    println!(
                        "TRACE {:.1} s #{} ({:.1}, {:.1}) v {:.1} (aims for {:.1}) along {:.1}, {:.2} m left of \
                         the line, k {:.3}, hold {:.2}, steer {:.2}, yaw rate {:.2}, slides {:.1} m/s, \
                         stuck {} {:?}, offset {:.2} to {:.2}, throttle {:.1} brake {:.1} gear {}, \
                         sees {}",
                        raced.time,
                        r.slot,
                        p.x,
                        p.z,
                        r.car.forward_speed(),
                        r.brain.profile.at(path, along),
                        along,
                        (p.xz() - point).dot(side),
                        path.value(&path.curvature, along),
                        path.value(&path.going.hold, along),
                        r.car.controls.steer,
                        r.car.body.angular_velocity.y,
                        (r.car.body.rotation.inverse() * r.car.body.velocity).x,
                        r.brain.stuck,
                        r.brain.recovery,
                        r.brain.offset,
                        r.brain.wanted,
                        r.car.controls.throttle,
                        r.car.controls.brake,
                        r.car.drivetrain.selected_gear(),
                        (r.brain.seen.iter())
                            .filter(|seen| (-15.0..40.0).contains(&seen.ahead))
                            .map(|seen| {
                                format!("[{:.1} {:.1} v{:.1}]", seen.ahead, seen.left, seen.speed)
                            })
                            .collect::<String>(),
                    );
                }
            }
            for (racer, before) in field.iter_mut().zip(befores) {
                fly(&mut racer.rescue, &mut racer.car, terrain, STEP);
                let p = racer.car.body.position;
                assert!(
                    p.is_finite(),
                    "the simulation blew up at {:.1} s",
                    raced.time
                );
                if racer.passed < course.total()
                    && course.next(racer.passed).crossed(before, p.xz())
                {
                    racer.passed += 1;
                    racer.passed_at = raced.time;
                    if course.ends_lap(racer.passed) {
                        let log = &mut racer.log;
                        log.laps.push(raced.time - log.lap_start);
                        log.lap_start = raced.time;
                    }
                }
                if racer.passed < course.total() && !racer.parked {
                    let racing = (&racer.car, &racer.brain, &racer.rescue);
                    racer.log.watch(terrain, course, racing, raced.time);
                }
            }
            if raced.time > COUNTDOWN as f32 {
                // Who's ahead of whom, a few metres either way, among those racing.
                let progress: Vec<Option<f32>> = (field.iter())
                    .map(|r| {
                        let racing = !r.rescue.has_car() && !r.parked;
                        (racing && r.passed < course.total()).then(|| r.progress(course))
                    })
                    .collect();
                for i in 0..field.len() {
                    for j in i + 1..field.len() {
                        let (Some(a), Some(b)) = (progress[i], progress[j]) else {
                            continue;
                        };
                        if (a - b).abs() > 3.0 {
                            let ahead = a > b;
                            if ahead_of[i][j].is_some_and(|was| was != ahead) {
                                raced.overtakes += 1;
                            }
                            ahead_of[i][j] = Some(ahead);
                        }
                    }
                }
            }
            assert!(
                raced.time < most,
                "not done in {most} s: {:?}",
                (field.iter())
                    .map(|r| (r.passed, r.car.body.position, r.brain.stuck, r.rescues))
                    .collect::<Vec<_>>()
            );
        }
        raced
    }

    /// `terrain` with `course`'s barriers among its obstacles: what racers' cars meet
    /// (`sim::step_car_in`), and touching them counts as touching a house.
    pub(super) fn with_barriers(terrain: &Terrain, course: &Course) -> Terrain {
        use crate::physics::collision::Obstacles;
        let mut among = terrain.clone();
        // (The map's boxes, then the barriers': as `sim::step_car_in` meets them.)
        let mut boxes: Vec<_> = (terrain.obstacles.keyed().into_iter())
            .map(|(key, b)| (key, *b))
            .collect();
        let barriers = crate::events::race::barrier_obstacles(&course.barriers, terrain);
        boxes.extend(
            (barriers.boxes.iter())
                .enumerate()
                .map(|(k, b)| ((u8::MAX, k as u32, 0), *b)),
        );
        among.obstacles = Obstacles::tiled(vec![std::sync::Arc::new(
            crate::physics::collision::Tile::new(boxes, 8.0),
        )]);
        among
    }

    /// The map with its houses, trees and fences to hit, as the server has it.
    /// (Built once for all the tests, each getting a copy.)
    pub(super) fn with_obstacles() -> Terrain {
        Terrain::baked()
    }

    /// The built-in catalogue's factory car of chassis `name`.
    /// (`name/1`: with its second engine, and so on.)
    fn factory(name: &str) -> CarSetup {
        let (name, option) = name.split_once('/').unwrap_or((name, "0"));
        CarSetup::factory(chassis(name), option.parse().unwrap())
    }

    /// Where to put a car mid-race (past the course's first gate) to try getting back: in
    /// the open `off` metres beside the road facing away from it, on the road facing back
    /// along it, or nose to the wall of a house beside the road.
    #[derive(Clone, Copy, Debug)]
    enum Put {
        Beside(f32),
        WrongWay,
        AtAWall,
    }

    impl Put {
        /// The spot and the yaw, the first looked at `from` m past the first gate.
        fn spot(
            self,
            terrain: &Terrain,
            course: &Course,
            setup: &CarSetup,
            from: f32,
        ) -> (Vec2, f32) {
            let gates = &course.gates;
            let yaw = |facing: Vec2| maths::atan2(-facing.x, -facing.y);
            let along = |i: usize| course.point(gates[0].s + from + 5.0 * i as f32);
            let clear = |p: Vec2, reach: f32| {
                (terrain.obstacles.near(p, reach))
                    .all(|o| o.center.distance(p) > reach + o.half.length())
            };
            let spots = (0..(course.length() - gates[0].s - from - 60.0) as usize / 5).map(along);
            match self {
                Put::Beside(off) => (spots.flat_map(|(point, way, _)| {
                    [1.0, -1.0].map(|sign| {
                        let side = Vec2::new(way.y, -way.x) * sign;
                        (point, point + side * off, yaw(side))
                    })
                }))
                // Nothing in the way back to the road either: no obstacles, water or slopes
                // steeper than 1 in 3.
                .find(|&(point, at, _)| {
                    let ground = |i: usize| {
                        let p = point.lerp(at, i as f32 / off);
                        (p, terrain.ground(p.x, p.y, f32::INFINITY))
                    };
                    clear(at, 8.0)
                        && (1..=off as usize).all(|i| {
                            let ((p, here), (_, before)) = (ground(i), ground(i - 1));
                            clear(p, 3.0)
                                && here.surface != crate::physics::surface::Surface::Water
                                && (here.height - before.height).abs() < 0.3
                        })
                })
                .map(|(_, at, yaw)| (at, yaw))
                .expect("somewhere in the open"),
                Put::WrongWay => {
                    let (point, way, _) = along(10);
                    (point, yaw(-way))
                }
                Put::AtAWall => {
                    let half_length = setup.hull.half.z;
                    (spots.flat_map(|(point, _, width)| {
                        (terrain.obstacles.near(point, 25.0)).filter_map(move |o| {
                            // The house's wall facing the road, the car's nose 0.8 m off it.
                            let axis = Vec2::from_angle(o.angle);
                            let perp = Vec2::new(-axis.y, axis.x);
                            let d = point - o.center;
                            let (x, y) = (d.dot(axis) / o.half.x, d.dot(perp) / o.half.y);
                            let (normal, half, across) = if x.abs() > y.abs() {
                                (axis * x.signum(), o.half.x, (y * o.half.y, o.half.y))
                            } else {
                                (perp * y.signum(), o.half.y, (x * o.half.x, o.half.x))
                            };
                            let wall = o.center + normal * half;
                            let off = wall.distance(point);
                            let fits = across.1 > 3.0 && across.0.abs() < across.1 - 1.5;
                            (fits && (width / 2.0 + 5.0..20.0).contains(&off))
                                .then(|| (wall + normal * (half_length + 0.8), yaw(-normal)))
                        })
                    }))
                    .find(|&(at, yaw)| {
                        let car = Car::spawn_at(setup.clone(), terrain, at.x, at.y, yaw);
                        let hull = car.setup.hull.placed(car.body.position, car.body.rotation);
                        (terrain.obstacles.near(at, 6.0)).all(|o| hull.contact(&o.obb()).is_none())
                    })
                    .expect("a house beside the road")
                }
            }
        }
    }

    /// The racing line round the ring kept on the road: built in a few ms, within the road
    /// less the widest car and the margin everywhere, clear of the houses, trees and
    /// fences, much less bent than the road's centre line and as good as solved (more
    /// sweeps make it hardly straighter).
    #[test]
    fn the_racing_line_cuts_the_corners_within_the_road() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let half_width = widest(&crate::catalogue::builtin());
        let started = std::time::Instant::now();
        let path = Path::on_the_road(&course, &terrain, half_width);
        let took = started.elapsed();
        let Sampled {
            points: centre,
            road,
            ..
        } = resample(&course.line, &course.widths, true, &[], (&[], 0.0)).unwrap();
        let bounds = bounds(&road, half_width);
        let even: Vec<(f32, f32)> = bounds.iter().map(|&b| (b, b)).collect();
        // How far past its bound from the road's centre line (its nearest segment) each
        // point is, at most.
        let n = centre.len();
        let used = (0..n)
            .map(|i| {
                let p = path.points[i];
                let off = (i + n - 8..i + n + 8)
                    .map(|j| {
                        let (a, b) = (centre[j % n], centre[(j + 1) % n]);
                        let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                        a.lerp(b, t).distance(p)
                    })
                    .fold(f32::INFINITY, f32::min);
                off - bounds[i]
            })
            .fold(f32::NEG_INFINITY, f32::max);
        // The nearest the line's points come to what stands by the road at its height.
        let heights = levels(&centre, true, &terrain, None);
        let nearest = (path.points.iter().zip(&heights))
            .map(|(&p, &height)| {
                (terrain.obstacles.near(p, 6.0))
                    .filter(|o| o.bottom < height + 1.5 && o.top > height + 0.3)
                    .map(|o| {
                        let axis = Vec2::from_angle(o.angle);
                        let d = p - o.center;
                        let local = Vec2::new(d.dot(axis), d.dot(Vec2::new(-axis.y, axis.x)));
                        (local.abs() - o.half).max(Vec2::ZERO).length()
                    })
                    .fold(f32::INFINITY, f32::min)
            })
            .fold(f32::INFINITY, f32::min);
        let reference = smooth(&centre, &bounds, true);
        let normals = normals(&reference, true);
        let room = road_room(&reference, &normals, &centre, &even, true);
        let flat = vec![1.0; centre.len()];
        let solve = |sweeps: usize| {
            let mut offsets = vec![0.0; centre.len()];
            least_curvature(
                &reference,
                &normals,
                &room,
                &flat,
                true,
                sweeps,
                &mut offsets,
            );
            (reference.iter().zip(&normals).zip(&offsets))
                .map(|((c, n), d)| c + n * d)
                .collect::<Vec<_>>()
        };
        let k2 = |points: &[Vec2]| curvatures(points, true).iter().map(|k| k * k).sum::<f32>();
        let (road, line, solved) = (
            k2(&centre),
            k2(&solve(LINE_SWEEPS)),
            k2(&solve(20 * LINE_SWEEPS)),
        );
        println!(
            "the racing line ({} points, the widest car's half width {half_width:.2} m) built in \
             {:.1} ms; curvature² summed {road:.3} along the centre, {line:.3} solved \
             ({solved:.3} with 20 times the sweeps), {:.3} cleared; nearest its bounds' edge \
             {used:+.3} m, nearest a house, tree or fence {nearest:.2} m",
            centre.len(),
            took.as_secs_f64() * 1e3,
            k2(&path.points),
        );
        assert!(
            used < LINE_MARGIN - WIDE_MARGIN + 0.01,
            "outside its bounds by {used} m"
        );
        // (A house's corner reaches into the road at (510, 2786): the line keeps to the
        // far edge of its room there, 1.25 m from it.)
        assert!(
            nearest > half_width + 0.25,
            "{nearest} m from a house, tree or fence"
        );
        assert!(line < road * 0.8, "{line} against {road}");
        assert!(line < solved * 1.02, "{line} against {solved}");
    }

    /// A course line that runs on past a point, back and on again over the same metres is
    /// driven once (no route in the events file folds: this is the safety net); a hairpin
    /// (back the other way, beside itself) stays as it is; and the Güßbach loop, whose
    /// start is just past where an on-ramp merges, has no bend a car can't turn.
    #[test]
    fn a_course_lines_fold_is_left_out() {
        let north = |x: f32, z: f32| Vec2::new(x, z);
        let folded = [
            north(0.0, 0.0),
            north(0.0, -100.0),
            north(0.5, -92.0),
            north(0.0, -200.0),
        ];
        let (line, widths) = unfolded(&folded, &[6.0; 4], false);
        assert_eq!(line.len(), widths.len());
        assert!(
            line.windows(2).all(|pair| pair[1].y < pair[0].y),
            "it still turns back"
        );
        assert_eq!((line[0], line[line.len() - 1]), (folded[0], folded[3]));
        // A hairpin: up, round and down 8 m beside the way up.
        let mut hairpin = vec![north(0.0, 0.0), north(0.0, -100.0)];
        hairpin.extend((1..8).map(|k| {
            let (sin, cos) = maths::sin_cos(k as f32 * std::f32::consts::PI / 8.0);
            north(4.0 - 4.0 * cos, -100.0 - 4.0 * sin)
        }));
        hairpin.extend([north(8.0, -100.0), north(8.0, 0.0)]);
        let length =
            |line: &[Vec2]| -> f32 { line.windows(2).map(|pair| pair[0].distance(pair[1])).sum() };
        let (line, _) = unfolded(&hairpin, &vec![6.0; hairpin.len()], false);
        assert!((length(&line) - length(&hairpin)).abs() < 0.01);
        // The Güßbach loop's path: nowhere tighter than a car's lock turns.
        let terrain = with_obstacles();
        let course = user_course(&terrain, "Güßbach-Mitte-Nord-Schleife", 1);
        let path = Path::new(&course, &terrain, widest(&crate::catalogue::builtin()));
        let tightest = (path.curvature.iter()).fold(0.0f32, |most, k| most.max(k.abs()));
        assert!(tightest < 0.2, "a bend of {:.1} m", 1.0 / tightest);
    }

    /// Where the gates of `course` are that `path` doesn't go through with room for a car
    /// `half_width` wide (m, half).
    pub(super) fn gates_missed(path: &Path, course: &Course, half_width: f32) -> Vec<Vec2> {
        let closed: Vec<Vec2> = if path.looped {
            (path.points.iter().copied())
                .chain([path.points[0]])
                .collect()
        } else {
            path.points.clone()
        };
        // (A sprint's first gate is its start: the cars come to it from the grid, and
        // the path begins there unless the grid is on another road.)
        let start = usize::from(!path.looped);
        (course.gates[start..].iter())
            .filter(|gate| {
                let narrow = crate::events::race::Gate {
                    half: gate.half - half_width,
                    ..**gate
                };
                !(closed.windows(2)).any(|pair| narrow.crossed(pair[0], pair[1]))
            })
            .map(|gate| gate.point)
            .collect()
    }

    /// The reference car's time over `path` (s), as `quicker` reckons it.
    fn reckoned(path: &Path) -> f32 {
        let v = speeds(
            &path.curvature,
            &path.going,
            (path.looped, false),
            REFERENCE,
            REFERENCE_POWER,
        );
        let n = v.len();
        (0..n)
            .map(|i| path.going.gaps[i] / ((v[i] + v[(i + 1) % n]) / 2.0).max(1.0))
            .sum()
    }

    /// The racing lines of the ring and the user's routes leave the road where that's
    /// quicker (prints where and how far, and what building them took): a reference car
    /// is quicker on each than on the line kept on the road, and on the tight routes a
    /// car on the line does leave it; the line's middle stays on the ground a car can drive on (the
    /// road and its verges) with room for the car's half width wherever it is off the
    /// road, clear of houses, trees, fences and the race's barriers, and goes through
    /// every gate.
    #[test]
    fn the_racing_line_leaves_the_road_where_that_is_quicker() {
        let terrain = with_obstacles();
        let half_width = widest(&crate::catalogue::builtin());
        let mut courses: Vec<(String, Course)> = (user_routes(&terrain).iter())
            .map(|route| (route.name.clone(), Course::new(route, 1)))
            .collect();
        courses.push(("RING".into(), ring(&terrain)));
        for (name, course) in &courses {
            let started = std::time::Instant::now();
            let path = Path::new(course, &terrain, half_width);
            let took = started.elapsed().as_secs_f64() * 1e3;
            let started = std::time::Instant::now();
            let road = Path::on_the_road(course, &terrain, half_width);
            let road_took = started.elapsed().as_secs_f64() * 1e3;
            // How far past the road's edge the line's middle is (m; negative: inside).
            let out = |path: &Path, i: usize| path.edges[i].0.max(-path.edges[i].1);
            let n = path.points.len();
            let outside = (0..n).filter(|&i| out(&path, i) > 0.0).count();
            let farthest = (0..n)
                .map(|i| out(&path, i))
                .fold(f32::NEG_INFINITY, f32::max);
            let (cut, kept) = (reckoned(&path), reckoned(&road));
            println!(
                "{name}: {n} points built in {took:.0} ms ({road_took:.0} ms kept on the road); \
                 the reference car {cut:.1} s ({kept:.1} s on the road); the line's middle past \
                 the road's edge at {outside} points, {farthest:.2} m at most"
            );
            assert!(cut <= kept * 1.002, "{name}: {cut} s against {kept} s");
            let among = with_barriers(&terrain, course);
            // (The road's own height along the line: under a bridge, not its deck's.)
            let mut height = f32::NEG_INFINITY;
            for i in 0..n {
                let p = path.points[i];
                height = terrain.ground(p.x, p.y, height + 0.5).height;
                if out(&path, i) + half_width <= 0.0 {
                    continue;
                }
                // With a side past the road's edge: on its ground, and clear.
                let (right, left) = path.ground[i];
                assert!(
                    right <= -half_width && left >= half_width,
                    "{name}: at {p} the ground goes ({right}, {left}) from the line"
                );
                let nearest = (among.obstacles.near(p, 6.0))
                    .filter(|o| o.bottom < height + 1.5 && o.top > height + 0.3)
                    .map(|o| {
                        let axis = Vec2::from_angle(o.angle);
                        let d = p - o.center;
                        let local = Vec2::new(d.dot(axis), d.dot(Vec2::new(-axis.y, axis.x)));
                        (local.abs() - o.half).max(Vec2::ZERO).length()
                    })
                    .fold(f32::INFINITY, f32::min);
                assert!(
                    nearest > half_width + 0.25,
                    "{name}: at {p}, {nearest} m from a house, tree, fence or barrier"
                );
            }
            // Through every gate, with room for the car.
            let missed = gates_missed(&path, course, half_width);
            assert!(
                missed.is_empty(),
                "{name}: the line misses gates at {missed:?}"
            );
        }
        // (The tight ones: narrow roads, sharp corners.)
        for name in ["Grubenholz-Schleife", "Geracher Dorfrunde"] {
            let course = &courses.iter().find(|(n, _)| n == name).unwrap().1;
            let path = Path::new(course, &terrain, half_width);
            let road = Path::on_the_road(course, &terrain, half_width);
            let (cut, kept) = (reckoned(&path), reckoned(&road));
            assert!(cut < kept * 0.985, "{name}: {cut} s against {kept} s");
            assert!(
                (path.edges.iter()).any(|&(right, left)| right.max(-left) + half_width > 0.0),
                "{name}: the widest car's side never leaves the road"
            );
        }
    }

    /// A bot (the hatch at `skill`) put off the road (in a field beside it, facing away
    /// from it), on it facing the wrong way or nose to a wall, mid-race (the first spot
    /// looked at `from` m past the first gate), gets back into the race: R (the helicopter
    /// to the last gate) with resets, backing out and turning by itself without.
    fn put_back(terrain: &Terrain, course: &Course, put: Put, resets: bool, skill: f32, from: f32) {
        let mut racer = Racer::on_grid(terrain, course, factory("Vireo"), 0, skill);
        // Off the grid and through the first gate, then put there.
        let field = std::slice::from_mut(&mut racer);
        race_field(terrain, course, field, (resets, true), 60.0, |_, r| {
            r[0].passed >= 1
        });
        let (at, yaw) = put.spot(terrain, course, &racer.car.setup, from);
        // The gates before it count as passed.
        let (s, ..) = course.nearest(at, 0.0, course.length()).unwrap();
        racer.passed = course.gates.iter().take_while(|g| g.s < s + 20.0).count();
        let goal = racer.passed + 2;
        let mut car = Car::spawn_at(racer.car.setup.clone(), terrain, at.x, at.y, yaw);
        Brain::prepare(&mut car);
        racer.car = car;
        let start = racer.brain.stuck;
        let field = std::slice::from_mut(&mut racer);
        let raced = race_field(terrain, course, field, (resets, true), 240.0, |_, r| {
            r[0].passed >= goal
        });
        let tries = racer.brain.stuck - start;
        println!(
            "{put:?} at {at}, resets {resets}, skill {skill}: through two more gates in {:.1} s, \
             {tries} tries, {} rescues",
            raced.time, racer.rescues
        );
        if resets {
            assert_eq!(racer.rescues, tries, "{put:?}: R each time");
        } else {
            assert_eq!(racer.rescues, 0);
        }
        // (Nose to a wall it can only back out; in a field, it may turn round and come
        // back by itself.)
        if matches!(put, Put::AtAWall) {
            assert!(tries >= 1, "{put:?}: got stuck");
        }
    }

    /// A crash having switched its engine off, a bot starts it and drives on by itself,
    /// without getting stuck first: a manual, an automatic (its starter turns in N or P
    /// only) and a dual-clutch one.
    #[test]
    fn a_bot_drives_on_after_a_crash_cut_its_engine() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        for trim in ["vireo.1-6", "harlow.5-0-auto", "shrike.3-6"] {
            let mut racer = Racer::on_grid(&terrain, &course, CarSetup::named(trim), 0, 0.88);
            let field = std::slice::from_mut(&mut racer);
            race_field(&terrain, &course, field, (true, true), 60.0, |_, r| {
                r[0].passed >= 1
            });
            racer.car.struck(Vec3::X * 20.0);
            racer.car.rolling(0.0);
            racer.car.drivetrain.rpm = 0.0;
            assert!(!racer.car.drivetrain.running && racer.car.impact.cut);
            let (stuck, goal) = (racer.brain.stuck, racer.passed + 2);
            let mut running = None;
            let field = std::slice::from_mut(&mut racer);
            race_field(&terrain, &course, field, (true, true), 60.0, |time, r| {
                if r[0].car.drivetrain.running && r[0].car.drivetrain.selected_gear() > 0 {
                    running.get_or_insert(time);
                }
                r[0].passed >= goal
            });
            let running = running.unwrap();
            println!("{trim}: running and in gear {running:.2} s after the crash");
            assert!(running < 5.0, "{trim}: {running} s");
            assert_eq!((racer.brain.stuck, racer.rescues), (stuck, 0), "{trim}");
            assert!(!racer.car.impact.cut);
        }
    }

    /// `put_back` on the RING at skill 0.88, from 60 m past the first gate (nose to a wall:
    /// from 300 m on, as before that the front gardens' fences stand between the houses and
    /// the road, and the wall found then is a corner the bot steers away from). A test
    /// each: they run side by side.
    fn put_back_on_the_ring(put: Put, resets: bool) {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let from = if matches!(put, Put::AtAWall) {
            300.0
        } else {
            60.0
        };
        put_back(&terrain, &course, put, resets, 0.88, from);
    }

    #[test]
    fn a_bot_put_off_the_road_gets_back_into_the_race_by_r() {
        put_back_on_the_ring(Put::Beside(22.0), true);
    }

    #[test]
    fn a_bot_put_off_the_road_gets_back_into_the_race_by_itself() {
        put_back_on_the_ring(Put::Beside(22.0), false);
    }

    #[test]
    fn a_bot_facing_the_wrong_way_gets_back_into_the_race_by_r() {
        put_back_on_the_ring(Put::WrongWay, true);
    }

    #[test]
    fn a_bot_facing_the_wrong_way_gets_back_into_the_race_by_itself() {
        put_back_on_the_ring(Put::WrongWay, false);
    }

    #[test]
    fn a_bot_nose_to_a_wall_gets_back_into_the_race_by_r() {
        put_back_on_the_ring(Put::AtAWall, true);
    }

    #[test]
    fn a_bot_nose_to_a_wall_gets_back_into_the_race_by_itself() {
        put_back_on_the_ring(Put::AtAWall, false);
    }

    /// A fast bot (the roadster at `fast`) behind a slow one (the hatch at `slow`) passes it
    /// without touching it, alongside on the straight from the grid. Gives the field back
    /// as the roadster finished.
    fn pass(terrain: &Terrain, course: &Course, slow: f32, fast: f32) -> [Racer; 2] {
        let mut field = [
            Racer::on_grid(terrain, course, factory("Vireo"), 0, slow),
            Racer::on_grid(terrain, course, factory("Merrow"), 1, fast),
        ];
        // When the roadster came alongside (its middle level with the hatch's) and when
        // it was by (6 m ahead): the time, where along the path and the curvature there;
        // and the least gap between their middles across the road while alongside.
        let (mut alongside, mut by) = (None, None);
        let mut closest = f32::INFINITY;
        let raced = race_field(
            terrain,
            course,
            &mut field,
            (true, true),
            300.0,
            |time, r| {
                let ahead = r[1].progress(course) - r[0].progress(course);
                let s = r[1].brain.along().unwrap_or(0.0);
                let at = (
                    time,
                    s,
                    r[1].brain.path.value(&r[1].brain.path.curvature, s),
                );
                if time > COUNTDOWN as f32 + 1.0 {
                    if alongside.is_none() && ahead > 0.0 {
                        alongside = Some(at);
                    }
                    if by.is_none() && ahead > 6.0 {
                        by = Some(at);
                    }
                    if ahead.abs() < 5.0 {
                        let d = r[1].car.body.position.xz() - r[0].car.body.position.xz();
                        closest = closest.min(d.length());
                    }
                }
                r[1].passed >= course.total()
            },
        );
        println!(
            "skills {slow}/{fast}: alongside {alongside:?}, by {by:?} (time, m along, \
             curvature), {closest:.2} m apart at the closest, the roadster through at {:.1} s \
             with the hatch {} gates of {} behind, contacts {:?}, {:.2} µs a think, {} stuck",
            raced.time,
            course.total() - field[0].passed,
            course.total(),
            raced.contacts,
            raced.thought.as_secs_f64() * 1e6 / f64::from(raced.thinks),
            field.iter().map(|r| r.brain.stuck).sum::<u32>()
        );
        let (_, _, curvature) = alongside.expect("the roadster came alongside");
        assert!(by.is_some(), "the roadster passed");
        // On the straight from the grid (a bend of over 50 m radius at most).
        assert!(curvature.abs() < 0.02, "alongside on a straight");
        assert!(field[0].passed < course.total(), "and stayed ahead");
        assert!(raced.contacts.is_empty(), "{:?}", raced.contacts);
        field
    }

    /// Also the roadster's laps of the RING: at a sane pace, touching nothing, never off
    /// the road.
    #[test]
    fn a_fast_bot_passes_a_slow_one_without_touching_it() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let [_, merrow] = pass(&terrain, &course, 0.6, 0.96);
        let log = &merrow.log;
        assert_eq!(log.laps.len(), 2, "{log:?}");
        let pace = course.length() / log.laps[1] * 3.6;
        println!(
            "the roadster's flying lap: {:.1} s, {pace:.0} km/h",
            log.laps[1]
        );
        assert!(pace > 45.0, "{pace:.0} km/h");
        assert_eq!(log.touched, 0, "touched: {log:?}");
        assert_eq!(log.off_road, 0, "off the road: {log:?}");
    }

    /// The pass and the recoveries again and again, the skills and the spots a little
    /// different each time (prints how many held).
    #[test]
    #[ignore]
    fn passing_and_getting_back_hold_up() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let held = |f: &dyn Fn()| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok();
        let mut failed = Vec::new();
        let mut runs = 0;
        for slow in [0.55, 0.6, 0.65] {
            for fast in [0.9, 0.96, 1.0] {
                runs += 1;
                if !held(&|| {
                    pass(&terrain, &course, slow, fast);
                }) {
                    failed.push(format!("pass {slow}/{fast}"));
                }
            }
        }
        for resets in [true, false] {
            for put in [
                Put::Beside(22.0),
                Put::Beside(15.0),
                Put::WrongWay,
                Put::AtAWall,
            ] {
                for (skill, from) in [(0.84, 60.0), (0.88, 200.0), (0.92, 600.0), (0.88, 1200.0)] {
                    runs += 1;
                    if !held(&|| put_back(&terrain, &course, put, resets, skill, from)) {
                        failed.push(format!("{put:?} resets {resets} skill {skill} from {from}"));
                    }
                }
            }
        }
        // Round a car standing on pole: on the ring and each of the user's routes, other
        // cars standing and going round it. (The loops' grids leave no room beside pole
        // between the fences and houses: there they wait, touching nothing.)
        let mut courses = vec![("RING".to_string(), course.clone())];
        for route in user_routes(&terrain) {
            courses.push((route.name.clone(), Course::new(&route, 1)));
        }
        for (name, course) in &courses {
            let room = !course.looped || name == "RING";
            for (standing, first, second) in [
                ("Merrow", ("Vireo", 0.78), ("Bothy", 0.88)),
                ("Bothy", ("Merrow", 0.96), ("Vireo", 0.96)),
                ("Vireo", ("Aldine", 0.88), ("Tessel", 0.78)),
            ] {
                runs += 1;
                let cars =
                    [first, second].map(|(car, skill)| (car.to_string(), factory(car), skill));
                let round = || {
                    let (past, raced) = round_a_standing_car(
                        &terrain,
                        course,
                        name,
                        factory(standing),
                        &cars,
                        60.0,
                    );
                    if room {
                        assert!(past.iter().all(|t| t.is_some_and(|t| t < 20.0)), "{past:?}");
                        assert!(raced.contacts.is_empty(), "{:?}", raced.contacts);
                    }
                };
                if !held(&round) {
                    failed.push(format!("{name}: round the {standing}"));
                }
            }
        }
        println!("{} of {runs} held; failed: {failed:?}", runs - failed.len());
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    /// `cars` (a name, the car, the skill) from `course`'s grid behind `standing` on pole
    /// (a player in neutral, cars colliding, resets on): how long after the green each
    /// took to be 10 m past it along the path (none: not within `most` s), and the
    /// contacts.
    fn round_a_standing_car(
        terrain: &Terrain,
        course: &Course,
        route: &str,
        standing: CarSetup,
        cars: &[(String, CarSetup, f32)],
        most: f32,
    ) -> (Vec<Option<f32>>, Raced) {
        let mut field = vec![Racer::on_grid(terrain, course, standing, 0, 1.0)];
        field[0].parked = true;
        for (slot, (_, setup, skill)) in cars.iter().enumerate() {
            field.push(Racer::on_grid(
                terrain,
                course,
                setup.clone(),
                slot + 1,
                *skill,
            ));
        }
        let mut past = vec![None; cars.len()];
        let green = COUNTDOWN as f32;
        let raced = race_field(
            terrain,
            course,
            &mut field,
            (true, true),
            green + most + 1.0,
            |time, r| {
                let standing = r[0].car.body.position.xz();
                for (racer, past) in r[1..].iter().zip(&mut past) {
                    let Some(s) = racer.brain.along() else {
                        continue;
                    };
                    let path = &racer.brain.path;
                    let (at, _) = path.nearest(standing, s - 60.0, s + 60.0);
                    if past.is_none() && path.ahead(at, s) > 10.0 {
                        *past = Some(time - green);
                    }
                }
                past.iter().all(Option::is_some) || time > green + most
            },
        );
        let times: Vec<String> = (cars.iter().zip(&past))
            .map(|((name, ..), t)| match t {
                Some(t) => format!("{name} {t:.1} s"),
                None => format!("{name} not in {most} s"),
            })
            .collect();
        let pushed = field[0].car.body.position.xz().distance(course.grid(0).0);
        println!(
            "{route}: round a car standing on pole: {}; contacts {} steps (first {:?}), the \
             standing car pushed {pushed:.1} m, stuck {:?}, rescues {:?}",
            times.join(", "),
            raced.contacts.len(),
            raced.contacts.first(),
            field[1..].iter().map(|r| r.brain.stuck).collect::<Vec<_>>(),
            field[1..].iter().map(|r| r.rescues).collect::<Vec<_>>(),
        );
        for racer in &field[1..] {
            assert_eq!(
                racer.log.touched, 0,
                "{route}: touched {:?}",
                racer.log.touched_at
            );
        }
        (past, raced)
    }

    #[test]
    fn bots_get_round_a_car_standing_on_the_rings_pole() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let cars = [
            ("Vireo B16".to_string(), factory("Vireo"), 0.96),
            ("Merrow R80".to_string(), factory("Merrow"), 0.96),
        ];
        let (past, raced) =
            round_a_standing_car(&terrain, &course, "RING", factory("Vireo"), &cars, 60.0);
        assert!(past.iter().all(|t| t.is_some_and(|t| t < 17.0)), "{past:?}");
        assert!(raced.contacts.is_empty(), "{:?}", raced.contacts);
    }

    #[test]
    fn bots_get_round_a_car_standing_on_the_hillclimbs_pole() {
        let terrain = with_obstacles();
        let name = "Wasserhäusle Hillclimb";
        let course = user_course(&terrain, name, 1);
        let cars = [
            ("Vireo B16".to_string(), factory("Vireo"), 0.96),
            ("Merrow R80".to_string(), factory("Merrow"), 0.96),
        ];
        let (past, raced) =
            round_a_standing_car(&terrain, &course, name, factory("Vireo"), &cars, 60.0);
        assert!(past.iter().all(|t| t.is_some_and(|t| t < 15.0)), "{past:?}");
        assert!(raced.contacts.is_empty(), "{:?}", raced.contacts);
    }

    /// What thinking costs with a full grid around (the 15 other racers within 60 m, all
    /// of them for the server's filter): printed, and a few µs at most. `cargo test --profile
    /// release-dev thinking_costs_little -- --ignored --nocapture`.
    #[test]
    #[ignore = "a wall-clock bound: run alone, on an idle machine"]
    fn thinking_costs_little_with_a_full_grid_around() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let mut racer = Racer::on_grid(&terrain, &course, factory("Vireo"), 0, 0.88);
        racer.car.hold = 0.0;
        let path = racer.brain.path.clone();
        let s0 = racer
            .brain
            .path
            .nearest_facing(racer.car.body.position.xz(), Vec2::NEG_Y)
            .0;
        let other = |i: usize, reach: f32| {
            let s = s0 + (i as f32 * 37.0) % (2.0 * reach) - reach;
            let (point, way, side) = path.frame(s);
            Other {
                at: point + side * ((i % 3) as f32 - 1.0) * 2.0,
                velocity: way * (15.0 + i as f32),
                forward: way,
                half_length: 2.1,
                half_width: 0.85,
            }
        };
        let others: Vec<Other> = (0..15).map(|i| other(i, 60.0)).collect();
        let sense = Sense {
            others: &others,
            traffic: &[],
            resets: true,
            taken: false,
            now: 0.0,
            terrain: None,
        };
        // Off the line once the reaction time is over.
        for _ in 0..120 {
            racer.brain.think(&racer.car, &sense);
        }
        let thinks = 20_000;
        let started = std::time::Instant::now();
        for _ in 0..thinks {
            std::hint::black_box(racer.brain.think(&racer.car, &sense));
        }
        let each = started.elapsed().as_secs_f64() * 1e6 / f64::from(thinks);
        let seen = racer.brain.seen.len();
        let alone = {
            let started = std::time::Instant::now();
            for _ in 0..thinks {
                std::hint::black_box(racer.brain.think(&racer.car, &Sense::default()));
            }
            started.elapsed().as_secs_f64() * 1e6 / f64::from(thinks)
        };
        println!(
            "{:.2} µs a think with {} cars around ({} seen), {alone:.2} µs alone",
            each,
            others.len(),
            seen
        );
        assert!(each < 20.0, "{each} µs");
    }
}
