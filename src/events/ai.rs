//! AI drivers (server side): a controller that drives a car round a race's course by the
//! same `DriverInput`s a player sends, so its car is simulated, judged and seen like any.
//!
//! Worked out once per route (the server, when its events are on the map): the `Path`, the
//! racing line (the line of least curvature within the road less the widest car and
//! `LINE_MARGIN`, clear of houses, trees and fences; a loop wraps round). Once per car: its
//! `Profile`, the speed it aims for at each point of the path, from the path's curvature
//! and the grip its tires have (`Grip::of`), times the driver's skill: `sqrt(a_lat / k)`,
//! then a backward pass for braking and a forward one for pulling away (what the bend
//! leaves of the grip). Every step, `Brain::think` reads the car's state and gives the
//! step's input: the path's own bend plus pure pursuit at a look-ahead of
//! `LOOK_TIME × speed + LOOK_LEAST` for what's off it, with the yaw rate damped, turned
//! into the steering axis by the car's lock; a PI loop on the target speed, split into
//! throttle and brake (easing off as the car slides or turns quicker than meant); ABS,
//! traction control and the automatic gearbox (`Brain::prepare`) on. At the start it's in
//! neutral like a player: it puts the car in gear during the countdown (`Car::hold`) and
//! goes a reaction time after the green light.

use std::sync::Arc;

use bevy::prelude::*;

use super::race::Course;
use crate::car::{Car, CarSetup, DriverInput};
use crate::physics::collision::Obb;
use crate::physics::rigid_body::RigidBody;
use crate::sim::STEP;
use crate::terrain::Terrain;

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
const G: f32 = 9.81;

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
    /// The line's length (a loop's lap; a sprint's from the start to the finish).
    pub length: f32,
    /// Where along it the first point is (m: a sprint's run-in, negative).
    first: f32,
    /// The distance between points (m).
    step: f32,
}

impl Path {
    /// The racing line along `course`'s roads for cars up to `half_width` (m, half their
    /// box's width), clear of what stands on `terrain` (its houses, trees and fences where
    /// they reach into the road). A sprint's begins on the road its grid is on
    /// (`run_in`) and goes on along the road past the finish (`run_out`).
    pub fn new(course: &Course, terrain: &Terrain, half_width: f32) -> Self {
        let (before, after) = if course.looped {
            (Vec::new(), Vec::new())
        } else {
            (run_in(course, terrain), run_out(course, terrain))
        };
        let looped = course.looped;
        let Some(sampled) = resample(&course.line, &course.widths, looped, &before, &after) else {
            let p = course.line.first().copied().unwrap_or_default();
            return Self {
                looped: false,
                points: vec![p, p + Vec2::NEG_Y * SPACING],
                widths: vec![6.0; 2],
                curvature: vec![0.0; 2],
                clear: vec![(f32::NEG_INFINITY, f32::INFINITY); 2],
                edges: vec![(-3.0, 3.0); 2],
                length: SPACING,
                first: 0.0,
                step: SPACING,
            };
        };
        let Sampled {
            points: centre,
            road,
            length,
            first,
            step,
        } = sampled;
        let bounds = bounds(&road, half_width);
        let Line {
            points,
            walls: clear,
            edges,
        } = racing_line(&centre, &road, &bounds, looped, terrain);
        let curvature = curvatures(&points, looped);
        Self {
            looped,
            points,
            widths: road,
            curvature,
            clear,
            edges,
            length,
            first,
            step,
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
    /// the run-out's end).
    pub fn point(&self, s: f32) -> Vec2 {
        let f = (s - self.first) / self.step;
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
    let by = |p: Vec2| {
        (way.windows(2))
            .map(|pair| {
                let ((a, width), (b, _)) = (pair[0], pair[1]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                a.lerp(b, t).distance(p) - width / 2.0
            })
            .fold(f32::INFINITY, f32::min)
    };
    if way.len() < 2 || spots.iter().any(|&p| by(p) > ON_ROAD) {
        return Vec::new();
    }
    way
}

/// A sprint's run-out: the road on from the finish (without it), as far as it goes up to
/// `RUN_OUT` and a little.
fn run_out(course: &Course, terrain: &Terrain) -> Vec<(Vec2, f32)> {
    let n = course.line.len();
    if n < 2 {
        return Vec::new();
    }
    let end = course.line[n - 1];
    let way = course.line[n - 1] - course.line[n - 2];
    let mut road = terrain.road_from(end, way, RUN_OUT + SPACING * 2.0);
    if road.first().is_none_or(|(p, _)| p.distance(end) > ON_ROAD) {
        return Vec::new();
    }
    road.remove(0);
    road
}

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
/// for `RUN_OUT`, straight on where that ends sooner (neither counted in the length).
/// None if it's too short.
fn resample(
    line: &[Vec2],
    widths: &[f32],
    looped: bool,
    before: &[(Vec2, f32)],
    after: &[(Vec2, f32)],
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
        ((start / step).floor() as usize, (RUN_OUT / step) as usize)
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

/// The line of least curvature within `bounds` of the road's `centre` (its points evenly
/// spaced; m either way, the car's middle), clear of what stands on `terrain`: offsets on
/// the normals of a smoothed reference line, within the road's room across it there
/// (`road_room`), solved by `least_curvature`, then narrowed by the houses, trees and
/// fences (`clear`) and solved again from there.
fn racing_line(
    centre: &[Vec2],
    road: &[f32],
    bounds: &[f32],
    looped: bool,
    terrain: &Terrain,
) -> Line {
    // (On the centre line's own normals the room across a sharp corner is too little: they
    // fan out at its point.)
    let reference = smooth(centre, bounds, looped);
    let normals = normals(&reference, looped);
    let mut room = road_room(&reference, &normals, centre, bounds, looped);
    let mut offsets = vec![0.0; centre.len()];
    least_curvature(
        &reference,
        &normals,
        &room,
        looped,
        LINE_SWEEPS,
        &mut offsets,
    );
    let wide: Vec<f32> = bounds
        .iter()
        .map(|b| b + LINE_MARGIN - WIDE_MARGIN)
        .collect();
    let wide = road_room(&reference, &normals, centre, &wide, looped);
    let mut walls = vec![(f32::NEG_INFINITY, f32::INFINITY); centre.len()];
    let narrowed = clear(
        &mut room, &mut walls, &wide, &offsets, &reference, &normals, terrain,
    );
    if narrowed {
        least_curvature(
            &reference,
            &normals,
            &room,
            looped,
            LINE_SWEEPS,
            &mut offsets,
        );
    }
    let points = (reference.iter().zip(&normals).zip(&offsets))
        .map(|((c, n), d)| c + n * d)
        .collect();
    let halves: Vec<f32> = road.iter().map(|w| w / 2.0).collect();
    let edges = road_room(&reference, &normals, centre, &halves, looped);
    let relative = |limits: &[(f32, f32)]| {
        (limits.iter().zip(&offsets))
            .map(|(&(least, most), d)| (least - d, most - d))
            .collect()
    };
    Line {
        points,
        walls: relative(&walls),
        edges: relative(&edges),
    }
}

/// A racing line (`racing_line`): its points, and how far right and left of each (m,
/// negative: right) the houses, trees and fences leave room for the widest car's middle
/// and where the road's edges are.
struct Line {
    points: Vec<Vec2>,
    walls: Vec<(f32, f32)>,
    edges: Vec<(f32, f32)>,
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
/// the most, m) the car's middle stays within `bounds` of the road's `centre` line (its
/// segments near the point), the stretch of it through the point (or the nearest).
fn road_room(
    reference: &[Vec2],
    normals: &[Vec2],
    centre: &[Vec2],
    bounds: &[f32],
    looped: bool,
) -> Vec<(f32, f32)> {
    let n = centre.len() as isize;
    let mut spans: Vec<(f32, f32)> = Vec::new();
    (0..n)
        .map(|i| {
            let (c, normal) = (reference[i as usize], normals[i as usize]);
            let bound = bounds[i as usize];
            spans.clear();
            for j in i - ROOM_SEGMENTS..i + ROOM_SEGMENTS {
                if !looped && (j < 0 || j + 1 >= n) {
                    continue;
                }
                let (a, b) = (
                    centre[j.rem_euclid(n) as usize],
                    centre[(j + 1).rem_euclid(n) as usize],
                );
                let axis = (b - a).normalize_or(Vec2::X);
                let segment = ((a + b) / 2.0, axis, Vec2::new(a.distance(b) / 2.0, 0.0));
                spans.extend(through(segment, bound.max(1e-3), c, normal));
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

/// The line of least curvature along `centre` (points evenly spaced): each point moved
/// sideways by its `offsets` (m, on the centre line's `normals`), each within its `room`
/// (the least and the most, m), so that the sum of the squared second differences of the
/// points is least. `sweeps` of Gauss–Seidel (over-relaxed) on `offsets` as they are, each
/// clamped into its room after its update; a loop wraps round, a sprint's ends stay where
/// they are.
fn least_curvature(
    centre: &[Vec2],
    normals: &[Vec2],
    room: &[(f32, f32)],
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
    // The second difference at `j`, if there's one (a sprint has none at its ends).
    let second = |points: &[Vec2], j: isize| -> Option<Vec2> {
        if !looped && (j < 1 || j > n as isize - 2) {
            return None;
        }
        Some(points[at(j - 1)] - points[at(j)] * 2.0 + points[at(j + 1)])
    };
    let (first, last) = if looped { (0, n) } else { (1, n - 1) };
    for _ in 0..sweeps {
        for i in first..last {
            let normal = normals[i];
            let (mut pull, mut weight) = (0.0, 0.0);
            for (j, c) in [
                (i as isize - 1, 1.0),
                (i as isize, -2.0),
                (i as isize + 1, 1.0),
            ] {
                if let Some(r) = second(&points, j) {
                    pull += c * normal.dot(r);
                    weight += c * c;
                }
            }
            let (least, most) = room[i];
            let d = (offsets[i] - LINE_RELAX * pull / weight).clamp(least, most.max(least));
            offsets[i] = d;
            points[i] = centre[i] + normal * d;
        }
    }
}

/// How far the line keeps from what stands by the road (m, the car's middle), and how
/// much farther than the line's room it looks for it (m).
const KEEP_OFF: f32 = 1.8;
const KEEP_OFF_REACH: f32 = 3.0;

/// The line's `room` at each point (the least and most offset on `normals` from `centre`)
/// narrowed so its middle keeps `KEEP_OFF` from the houses, trees and fences on `terrain`
/// at the road's height: each one shuts the offsets that come nearer it, and the line
/// keeps to the side of it with room, the side the line is on (`offsets`) if it can.
/// Where one leaves no room either side (a house's corner in the road), the line may use
/// the `wide` room (the road less the car's half width alone). `walls` (from no limits)
/// get the limits the houses, trees and fences alone set, those beyond the room too.
/// Whether any room was narrowed.
fn clear(
    room: &mut [(f32, f32)],
    walls: &mut [(f32, f32)],
    wide: &[(f32, f32)],
    offsets: &[f32],
    centre: &[Vec2],
    normals: &[Vec2],
    terrain: &Terrain,
) -> bool {
    let mut narrowed = false;
    for (i, (&c, &normal)) in centre.iter().zip(normals).enumerate() {
        let (mut least, mut most) = room[i];
        let height = terrain.ground(c.x, c.y, f32::INFINITY).height;
        let reach = least.abs().max(most.abs()) + KEEP_OFF + KEEP_OFF_REACH;
        for o in terrain.obstacles.near(c, reach) {
            if !(o.bottom < height + 1.5 && o.top > height + 0.3) {
                continue;
            }
            // (Also halfway to the points either side: a house's corner could reach in
            // between them.)
            let shape = (o.center, Vec2::from_angle(o.angle), o.half);
            let way = Vec2::new(-normal.y, normal.x) * SPACING / 2.0;
            let Some((a, b)) = ([c - way, c, c + way].into_iter())
                .filter_map(|c| through(shape, KEEP_OFF, c, normal))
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
        // Of the tires' grip along the car, the share the bend at `v` (m/s) and `k` (1/m)
        // leaves (the friction circle), but never all of it.
        let left_over = |v: f32, k: f32| {
            let sideways = (v * v * k.abs() / grip.lateral).min(1.0);
            (1.0 - sideways * sideways).sqrt().max(LEFT_OVER)
        };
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
            let braking = grip.braking * left_over(speeds[after], path.curvature[after]);
            let most = (speeds[after].powi(2) + 2.0 * braking * ds).sqrt();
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
            let accel = grip.accel * left_over(speeds[before], path.curvature[before]);
            let most = (speeds[before].powi(2) + 2.0 * accel * ds).sqrt();
            speeds[i] = speeds[i].min(most);
        }
        Self { speeds }
    }

    /// The speed aimed for `s` metres along `path`.
    pub fn at(&self, path: &Path, s: f32) -> f32 {
        path.value(&self.speeds, s)
    }
}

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
/// from a car behind it.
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
            radius: (setup.rear_z - setup.front_z) / setup.max_steer.tan(),
            short: 0.0,
            verge: 0.0,
            behind: f32::INFINITY,
            stood: 0.0,
            facing: Vec2::X,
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
            ..default()
        };
        if sense.taken {
            // The helicopter has the car: nothing to do (its place is found afresh once
            // it's set down).
            self.was_taken = true;
            self.recovery = None;
            (self.slow, self.off, self.wrong) = (0.0, 0.0, 0.0);
            (self.progress_at, self.no_progress) = (None, 0.0);
            self.integral = 0.0;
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
        if self.recovery.is_none()
            && gear <= 0
            && car.hold < IN_GEAR_BEFORE
            && self.since_shift >= SHIFT_AGAIN
        {
            input.shift = car.drivetrain.presses_to(&car.setup.engine, 1);
            self.since_shift = 0.0;
        }
        if !car.drivetrain.running {
            input.ignition_held = true;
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
            self.plan(room, off_left, speed, wanted_speed, &me)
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
        let most = (SIDEWAYS.0 + SIDEWAYS.1 * speed.abs()).min(SIDEWAYS.2);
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
        let offset = self.offset;

        // Steering: pure pursuit from the rear axle to a point ahead on the path (at the
        // offset).
        let wheelbase = car.setup.rear_z - car.setup.front_z;
        let rear = position - forward * car.setup.rear_z;
        // A point the car can reach: farther ahead while the arc to it is tighter than the
        // car turns (else it would circle round it, as from a grid spot facing elsewhere).
        let tightest = car.setup.max_steer.tan() / wheelbase;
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
            let target = point + side * offset.clamp(least, most);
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
            (CROSS_TRACK * (off_left - offset) / (speed.max(0.0) + CROSS_TRACK_SPEED)).atan()
                * forward.dot(way).max(0.0)
        };
        let wheel = (wheelbase * curvature).atan() - YAW_DAMPING * (yaw_rate - wanted_yaw) - back;
        let steer = (wheel / car.setup.max_steer).clamp(-1.0, 1.0);
        input.steer = Some(steer);

        // Pedals: a PI loop on the speed aimed for a little ahead.
        // No faster than the turn back to the path allows either (off it, or facing
        // elsewhere, as on a grid spot beside the road; the path's own bend is the
        // profile's), than the corners ahead allow at the offset, or than the car in the
        // way lets it.
        let turn = (self.grip.lateral / (curvature - bend).abs().max(1e-6)).sqrt();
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
                let v = (self.grip.lateral / k.abs().max(1e-6)).sqrt();
                aimed = aimed.min((v * v + 2.0 * self.grip.braking * d).sqrt());
            }
        }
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
                // And while it turns quicker than it means to (the rear coming round
                // before it slides far).
                let over = yaw_rate.abs() - wanted_yaw.abs();
                let calm = (1.0 - (over - YAW_EASE.0) / (YAW_EASE.1 - YAW_EASE.0)).clamp(0.0, 1.0);
                input.throttle = u.min(1.0) * ease.min(calm);
            } else {
                input.brake = (-u).min(1.0);
            }
        } else {
            input.brake = 1.0;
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
            self.blocked = count(self.blocked, speed.abs() < STUCK_SPEED && follow < 1.0);
            // Too near a car standing in its way to swing out round it: straight back as far
            // as it takes.
            let short = (self.short + SHORT_MORE).min(self.behind - BEHIND_GAP);
            if self.short > SHORT_LEAST && short > SHORT_LEAST && speed.abs() < STUCK_SPEED {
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
            let stopping = speed.max(0.0).powi(2) / (2.0 * self.grip.braking);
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
                input.reset = t == 0.0;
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
                input.steer = Some(lock);
                input.throttle = 0.0;
                input.brake = 0.0;
                let (mut t, mut waited) = (t, waited);
                // (Turning round: forwards again once the tail nears the road's edge.)
                let (edge_right, edge_left) = path.edges_at(s);
                let tail = off_left - forward.dot(side) * car.setup.hull.half.z;
                let stopping = speed.min(0.0).powi(2) / (2.0 * self.grip.braking);
                let edge = TURN_EDGE + stopping;
                if turning && t > 0.0 && (tail > edge_left - edge || tail < edge_right + edge) {
                    t = length;
                }
                // (Backed off as far as it meant to, or up to a car behind it.)
                if back_to.is_some_and(|to| path.ahead(to, s) <= 0.0)
                    || (t > 0.0
                        && self.behind < BEHIND_GAP + speed.powi(2) / (2.0 * self.grip.braking))
                {
                    t = length;
                }
                if t < length && waited < REVERSE_GIVE_UP {
                    if gear >= 0 {
                        // Stopped first, then into reverse.
                        input.brake = 1.0;
                        waited += dt;
                        if speed.abs() < REVERSE_SPEED_SHIFT && self.since_shift >= SHIFT_AGAIN {
                            input.shift = car.drivetrain.presses_to(&car.setup.engine, -1);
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
    /// next stretch: within the road, `SIDE_MARGIN` from its edges, and as far from the
    /// houses, trees and fences as the line keeps (`Path::clear`) from a little behind to
    /// `ROOM_AHEAD` ahead (and `WALLS_TIME` at its speed); the line itself always.
    fn room(&self, path: &Path, s: f32, car: &Car) -> Room {
        let half = car.setup.hull.half.x;
        let ahead = s + ROOM_AHEAD;
        // (Narrower by as much as the road narrows ahead.)
        let narrows = ((path.width(s) - path.width(ahead)) / 2.0).max(0.0);
        // (And by the edges a little ahead: the line crosses the road, so they move across
        // it as the car goes on.)
        let (mut right, mut left) = path.edges_at(s);
        let reach = EDGES_TIME * car.forward_speed().max(0.0);
        for i in 1..=(reach / SPACING).ceil() as usize {
            let (r, l) = path.edges_at(s + (i as f32 * SPACING).min(reach));
            (right, left) = (right.max(r), left.min(l));
        }
        let (road_right, road_left) = (
            right + half + SIDE_MARGIN + narrows,
            left - half - SIDE_MARGIN - narrows,
        );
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
        let open = 1.0 - shut * slowly;
        Room {
            right: road_right.max(walls.0).min(0.0) * open,
            left: road_left.min(walls.1).max(0.0) * open,
            walls,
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
    fn plan(&mut self, room: Room, my_left: f32, speed: f32, wanting: f32, me: &Other) -> f32 {
        self.verge = 0.0;
        self.short = 0.0;
        if self.seen.is_empty() {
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
            if seen.speed.abs() < STANDING {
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
                    if seen.speed < -ONCOMING {
                        if gap < (speed.max(0.0) - seen.speed) * MEET_TIME {
                            can = 0.0;
                        }
                    } else if gap < FOLLOW_RANGE {
                        can = can.min(seen.speed.max(0.0));
                    }
                }
            }
            cost + SLOWER_COST * (wanting - can).max(0.0)
        };
        let spread = (0..OFFSETS)
            .map(|i| wide.right + (wide.left - wide.right) * i as f32 / (OFFSETS - 1) as f32);
        let (best, least) = (spread.chain([wide.clamp_now(self.wanted), room.clamp_now(0.0)]))
            .map(|o| (o, cost(o)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0.0, 0.0));
        let mut most = f32::INFINITY;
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
            stands |= seen.speed.abs() < STANDING && gap < FOLLOW_RANGE;
            // A car that's stood in its way a while (not one pulling away) and that it means
            // to go round: on slowly while there's room to swing out (two arcs, `SWING`
            // times as wide as the lock turns, from where it is across to clear of it).
            let going_to = room.wide(self.verge).clamp_now(self.wanted);
            if seen.speed.abs() < STANDING
                && self.stood >= STOOD
                && (going_to - seen.left).abs() >= clear
            {
                // (Turning towards it by `φ` already, the first arc turns on to `θ`, the
                // second back to the path's way: across r(1 + cos φ - 2 cos θ), along
                // r(2 sin θ - sin φ).)
                let r = SWING * self.radius;
                let towards = (going_to - seen.left).signum();
                let (cos_phi, sin_phi) = (self.facing.x.max(0.0), self.facing.y * towards);
                let across = (clear - (my_left - seen.left).abs()).max(0.0);
                let cos = ((1.0 + cos_phi - across / r) / 2.0).clamp(-1.0, 1.0);
                let need = (r * (2.0 * (1.0 - cos * cos).sqrt() - sin_phi)).max(0.0);
                if gap > need {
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
/// A bend within `CORNERS_AHEAD` sharper than the first (1/m) shuts the room across the
/// road towards the line, one as sharp as the second down to it.
const BEND_SHUTS: (f32, f32) = (0.02, 0.06);
/// The room across the road is the least over this far ahead (m); for the houses, trees
/// and fences, farther by this long at its speed (s).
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
            Self::Dragster(_) => None,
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
                    Box::new(Brain::new(path.clone(), &car.setup, *skill, *reaction))
                });
                brain.think(car, sense)
            }
            // (It shifts and works the clutch itself.)
            Self::Dragster(driver) => driver.drive(car, sense.now, sense.terrain),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::{CarSetup, ResetRule};
    use crate::events::race::{COUNTDOWN, Course};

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
        /// Where that was.
        widest_at: Vec2,
        /// The farthest the car's middle was from the racing line past the first gate (m),
        /// and where.
        strayed: f32,
        strayed_at: Vec2,
        top_speed: f32,
        /// Steps the car's body touched a house, tree or fence in.
        touched: u32,
        /// Where it first touched one, and when (s).
        touched_at: Option<(Vec2, f32)>,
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
        let path = Arc::new(Path::new(
            course,
            terrain,
            widest(&crate::catalogue::builtin()),
        ));
        let mut brain = Brain::new(path, &car.setup, skill, 0.3);
        let mut run = Run {
            laps: Vec::new(),
            widest: f32::NEG_INFINITY,
            widest_at: Vec2::ZERO,
            strayed: 0.0,
            strayed_at: Vec2::ZERO,
            top_speed: 0.0,
            touched: 0,
            touched_at: None,
            thought: std::time::Duration::ZERO,
            steps: 0,
        };
        let (mut time, mut green, mut lap_start) = (0.0, None, 0.0);
        let mut passed = 0;
        let mut on_line = false;
        while passed < course.total() {
            let before = car.body.position.xz();
            let thinking = std::time::Instant::now();
            let input = brain.think(&car, &Sense::default());
            run.thought += thinking.elapsed();
            run.steps += 1;
            car.drive(&input, STEP);
            crate::sim::step_car(&mut car, terrain, STEP);
            time += STEP;
            let p = car.body.position;
            assert!(p.is_finite(), "the simulation blew up at {time:.1} s");
            let mut contacts = Vec::new();
            let hull = car.setup.hull.placed(p, car.body.rotation);
            terrain.obstacles.contacts(&hull, &mut contacts);
            if !contacts.is_empty() {
                run.touched += 1;
                run.touched_at.get_or_insert((p.xz(), time));
            }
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
                    if off - half > run.widest {
                        (run.widest, run.widest_at) = (off - half, p.xz());
                    }
                    let path = &brain.path;
                    let s = brain.along().unwrap_or(0.0);
                    let strayed = path.nearest(p.xz(), s - 10.0, s + 10.0).1;
                    if passed > 0 && strayed > run.strayed {
                        (run.strayed, run.strayed_at) = (strayed, p.xz());
                    }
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
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let length = course.length();
        let setup_half = setup.hull.half.x;
        let run = race(&terrain, &course, setup, skill, 600.0);
        let flying = run.laps[1];
        println!(
            "{trim} on the ring ({length:.0} m): laps {:.1} s and {flying:.1} s ({:.0} km/h on \
             the flying lap), top {:.0} km/h, widest {:+.2} m past the road's half width (at {}; \
             its side {:.2} m from the edge at the closest), {:.2} m off the line at most (at {}), {:.1} \
             µs a step thinking, {} steps touching a house or tree",
            run.laps[0],
            length / flying * 3.6,
            run.top_speed * 3.6,
            run.widest,
            run.widest_at,
            -(run.widest + setup_half),
            run.strayed,
            run.strayed_at,
            run.thought.as_secs_f64() * 1e6 / f64::from(run.steps),
            run.touched
        );
        assert_eq!(run.touched, 0, "{trim}: touched a house or tree: {run:?}");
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

    /// The user's own routes in the repo's events list (the embedded copy), resolved along
    /// the roads as the server does.
    fn user_routes(terrain: &Terrain) -> Vec<crate::events::race::Route> {
        let mut events = crate::events::parse(crate::events::LIST).unwrap();
        events.retain(|event| !event.routes.is_empty());
        crate::events::resolve(&mut events, terrain).unwrap();
        events.into_iter().flat_map(|event| event.routes).collect()
    }

    /// The user's route called `name`, driven so many laps (a sprint once).
    fn user_course(terrain: &Terrain, name: &str, laps: u8) -> Course {
        let routes = user_routes(terrain);
        let route = (routes.iter().find(|route| route.name == name))
            .unwrap_or_else(|| panic!("no route {name}"));
        Course::new(route, laps)
    }

    /// `cars` (a name, the car, the skill) from `course`'s grid (in that order from pole)
    /// to the finish, as the server races them (resets and collisions on): prints each
    /// one's laps, its side's closest approach to the road's edge (negative: over it; at
    /// hairpins tighter than its lock turns apart), the steps its middle was off the road's
    /// surface, where it first touched a house, tree or fence, how often it got stuck and R
    /// called the helicopter, and when the racers touched each other. Each finishes
    /// without touching anything or its middle leaving the road but at such hairpins.
    fn drive_route(
        terrain: &Terrain,
        course: &Course,
        route: &str,
        cars: &[(String, CarSetup, f32)],
    ) {
        let mut field: Vec<Racer> = (cars.iter().enumerate())
            .map(|(slot, (_, setup, skill))| {
                Racer::on_grid(terrain, course, setup.clone(), slot, *skill)
            })
            .collect();
        let most = COUNTDOWN as f32 + 60.0 + course.length() * f32::from(course.laps) / 8.0;
        let total = course.total();
        let raced = race_field(terrain, course, &mut field, (true, true), most, |_, r| {
            r.iter().all(|r| r.passed >= total)
        });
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
                 closest (at {}){hairpin}, {} steps with its middle off the road (first {:?}; \
                 {} at hairpins), {} steps touching (first {:?}), stuck {}, rescues {}",
                course.length(),
                laps.join(" / "),
                -(log.widest.0 + half),
                log.widest.1,
                log.off_road,
                log.off_road_at,
                log.off_at_hairpins,
                log.touched,
                log.touched_at,
                racer.brain.stuck,
                racer.rescues,
            );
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
        for ((name, ..), racer) in cars.iter().zip(&field) {
            assert_eq!(
                racer.log.touched, 0,
                "{route}: {name} touched: {:?}",
                racer.log
            );
            assert_eq!(
                racer.log.off_road, 0,
                "{route}: {name} off the road: {:?}",
                racer.log
            );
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

    /// Every factory car at the difficulties' skills alone on each of the user's routes
    /// (prints how each went).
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
        laps: Vec<f32>,
        green: Option<f32>,
        lap_start: f32,
        on_line: bool,
        widest: (f32, Vec2),
        /// The same at hairpins tighter than its lock turns.
        hairpin: (f32, Vec2),
        /// Steps its middle was off the road's surface (not at such hairpins), where it
        /// first was, and steps it was at hairpins.
        off_road: u32,
        off_road_at: Option<(Vec2, f32)>,
        off_at_hairpins: u32,
        touched: u32,
        touched_at: Option<(Vec2, f32)>,
    }

    impl Default for Log {
        fn default() -> Self {
            Self {
                laps: Vec::new(),
                green: None,
                lap_start: 0.0,
                on_line: false,
                widest: (f32::NEG_INFINITY, Vec2::ZERO),
                hairpin: (f32::NEG_INFINITY, Vec2::ZERO),
                off_road: 0,
                off_road_at: None,
                off_at_hairpins: 0,
                touched: 0,
                touched_at: None,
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
            if self.green.is_none() && car.hold <= 0.0 {
                self.green = Some(time);
                self.lap_start = time;
            }
            if rescue.has_car() {
                return;
            }
            let p = car.body.position;
            let mut contacts = Vec::new();
            let hull = car.setup.hull.placed(p, car.body.rotation);
            terrain.obstacles.contacts(&hull, &mut contacts);
            if !contacts.is_empty() {
                self.touched += 1;
                self.touched_at.get_or_insert((p.xz(), time));
            }
            // Near a bend tighter than its lock turns, kept apart.
            let setup = &car.setup;
            let tightest = setup.max_steer.tan() / (setup.rear_z - setup.front_z);
            let path = &brain.path;
            let s = brain.along().unwrap_or(0.0);
            let hairpin = (-HAIRPIN_NEAR..=HAIRPIN_NEAR).any(|j| {
                let k = path.value(&path.curvature, s + j as f32 * SPACING);
                k.abs() > HAIRPIN_SHARE * tightest
            });
            // Its middle off the road's surface (a junction's paving counts as road).
            use crate::physics::surface::Surface;
            let surface = terrain.surface(p.x, p.z);
            if !matches!(
                surface,
                Surface::Asphalt | Surface::Cobbles | Surface::Gravel | Surface::Dirt
            ) {
                if hairpin {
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
            let (at, yaw) = course.grid(slot);
            let mut car = Car::spawn_at(slot, setup, terrain, at.x, at.y, yaw);
            car.drivetrain.neutral();
            car.parking_brake = false;
            car.hold = COUNTDOWN as f32;
            Brain::prepare(&mut car);
            let path = Arc::new(Path::new(
                course,
                terrain,
                widest(&crate::catalogue::builtin()),
            ));
            let brain = Brain::new(path, &car.setup, skill, 0.3);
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

    /// What happened as `field` raced: the contacts between racers (pairs of slots), and
    /// how long it took (s).
    #[derive(Debug, Default)]
    struct Raced {
        contacts: Vec<(usize, usize, f32)>,
        time: f32,
        thought: std::time::Duration,
        thinks: u32,
    }

    /// Races `field` round `course` (resets as `resets` says, cars colliding as `collide`
    /// says) until `done` says so or `most` seconds pass (a failure), stepping it as the
    /// server does: each brain thinks, R calls the rescue (to the last gate passed), the
    /// cars are stepped, meet, the rescues fly; gates judged as the server does.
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
        while !done(raced.time, field) {
            let all: Vec<Other> = (field.iter())
                .map(|r| Other::of(&r.car.body, &r.car.setup.hull))
                .collect();
            let mut inputs = Vec::new();
            for (i, racer) in field.iter_mut().enumerate() {
                if racer.parked {
                    inputs.push(DriverInput::default());
                    continue;
                }
                Brain::prepare(&mut racer.car);
                let others: Vec<Other> = (all.iter().enumerate())
                    .filter(|&(j, _)| j != i && collide)
                    .map(|(_, o)| *o)
                    .collect();
                let sense = Sense {
                    others: &others,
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
            for (racer, input) in field.iter_mut().zip(inputs) {
                if input.reset && !racer.rescue.busy() {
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
                crate::sim::step_car(&mut racer.car, terrain, STEP);
            }
            if collide {
                for i in 0..field.len() {
                    for j in i + 1..field.len() {
                        let (a, b) = field.split_at_mut(j);
                        let (a, b) = (&mut a[i].car, &mut b[0].car);
                        if crate::sim::collide_cars(a, b, STEP) {
                            raced.contacts.push((i, j, raced.time));
                        }
                    }
                }
            }
            raced.time += STEP;
            step += 1;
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

    /// The map with its houses, trees and fences to hit, as the server has it.
    /// (Built once for all the tests, each getting a copy.)
    fn with_obstacles() -> Terrain {
        static BUILT: std::sync::LazyLock<Terrain> = std::sync::LazyLock::new(|| {
            let mut terrain = Terrain::baked();
            terrain.obstacles = crate::obstacles::build(&terrain);
            terrain
        });
        BUILT.clone()
    }

    /// The built-in catalogue's factory car of chassis `name`.
    fn factory(name: &str) -> CarSetup {
        CarSetup::factory(chassis(name), 0)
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
            let yaw = |facing: Vec2| (-facing.x).atan2(-facing.y);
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
                        let car = Car::spawn_at(0, setup.clone(), terrain, at.x, at.y, yaw);
                        let hull = car.setup.hull.placed(car.body.position, car.body.rotation);
                        (terrain.obstacles.near(at, 6.0)).all(|o| hull.contact(&o.obb()).is_none())
                    })
                    .expect("a house beside the road")
                }
            }
        }
    }

    /// The racing line round the ring: built in a few ms, within the road less the widest
    /// car and the margin everywhere, clear of the houses, trees and fences, much less bent
    /// than the road's centre line and as good as solved (more sweeps make it hardly
    /// straighter).
    #[test]
    fn the_racing_line_cuts_the_corners_within_the_road() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        let half_width = widest(&crate::catalogue::builtin());
        let started = std::time::Instant::now();
        let path = Path::new(&course, &terrain, half_width);
        let took = started.elapsed();
        let Sampled {
            points: centre,
            road,
            ..
        } = resample(&course.line, &course.widths, true, &[], &[]).unwrap();
        let bounds = bounds(&road, half_width);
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
        let nearest = (path.points.iter().zip(&centre))
            .map(|(&p, &c)| {
                let height = terrain.ground(c.x, c.y, f32::INFINITY).height;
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
        let room = road_room(&reference, &normals, &centre, &bounds, true);
        let solve = |sweeps: usize| {
            let mut offsets = vec![0.0; centre.len()];
            least_curvature(&reference, &normals, &room, true, sweeps, &mut offsets);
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
        let mut car = Car::spawn_at(0, racer.car.setup.clone(), terrain, at.x, at.y, yaw);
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

    #[test]
    fn a_bot_put_off_the_road_or_the_wrong_way_gets_back_into_the_race() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        for resets in [true, false] {
            for put in [Put::Beside(22.0), Put::WrongWay, Put::AtAWall] {
                // (A house nose to the road from 300 m on: before that the front gardens' fences
                // stand between the houses and the road, and the wall found then is a corner
                // the bot steers away from.)
                let from = if matches!(put, Put::AtAWall) {
                    300.0
                } else {
                    60.0
                };
                put_back(&terrain, &course, put, resets, 0.88, from);
            }
        }
    }

    /// A fast bot (the roadster at `fast`) behind a slow one (the hatch at `slow`) passes it
    /// without touching it, alongside on the straight from the grid.
    fn pass(terrain: &Terrain, course: &Course, slow: f32, fast: f32) {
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
    }

    #[test]
    fn a_fast_bot_passes_a_slow_one_without_touching_it() {
        let terrain = with_obstacles();
        let course = ring(&terrain);
        pass(&terrain, &course, 0.6, 0.96);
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
                if !held(&|| pass(&terrain, &course, slow, fast)) {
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
