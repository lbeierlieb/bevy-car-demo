//! Hunters that come at the one they're after from the front: two at once come one behind the other (`before`,
//! `Player::staggers`), the second far enough behind that who steers round the first has just come out of that, and on the
//! other side of the road. No more than two are arranged so; a third only keeps its distance. Each does it by itself, by
//! what it sees of the other.

use bevy::prelude::*;

use super::Other;
use super::chase::*;
use super::manoeuvre::{Pose, Shape};
use crate::car::{Car, DriverInput};
use crate::net::protocol::PlayerId;
use crate::road_graph::OnRoad;

/// One comes at another from the front within so far (m), no farther to its side than this (m, and so much more for
/// every metre between them, as roads bend), both faster than this (m/s).
const COMES: f32 = 220.0;
const ASIDE: (f32, f32) = (6.0, 0.25);
const DRIVES: f32 = 5.0;
/// Who's first of two: with so much of a start for the lower number (m), so they agree.
const FIRST: f32 = 3.0;
/// The second is there so long after the first (s), at least and at most so far behind it (m).
const APART: f32 = 0.9;
const LEAST: f32 = 18.0;
const MOST: f32 = 45.0;
/// It takes the other side of a road at least so wide (m), if it's this straight ahead (the cosine).
const SIDES: f32 = 5.0;
const STRAIGHT: f32 = 0.97;

/// Whether `car` comes at `target` from the front.
fn comes(car: &Other, target: &Other) -> bool {
    let to = target.at - car.at;
    let (v, u) = (car.velocity.length(), target.velocity.length());
    v > DRIVES
        && u > DRIVES
        && car.velocity.dot(target.velocity) < -0.7 * u * v
        && car.velocity.dot(to) > 0.0
        && to.length() < COMES
        && (to.perp_dot(target.velocity) / u).abs() < ASIDE.0 + ASIDE.1 * to.length()
}

/// Coming at `target` from the front, who does so just before `id`, and whether that's the first.
pub(super) fn before(seen: &[Seen], id: PlayerId, target: &Seen) -> Option<(Other, bool)> {
    let me = seen.iter().find(|seen| seen.id == id)?;
    if !comes(&me.car, &target.car) {
        return None;
    }
    let far = |seen: &Seen| seen.car.at.distance(target.car.at);
    let first = |other: &&Seen| {
        let start = if other.id < id { -FIRST } else { FIRST };
        other.id != id
            && other.chases
            && (other.height - me.height).abs() < 3.0
            && comes(&other.car, &target.car)
            && far(other) + start < far(me)
    };
    let count = seen.iter().filter(first).count();
    let last = (seen.iter().filter(first)).max_by(|a, b| far(a).total_cmp(&far(b)))?;
    Some((last.car, count == 1))
}

impl Player {
    /// Behind `other`, that comes at `target` before it: `input` keeps its distance, on the other side of the road if
    /// it's the `second`.
    pub(super) fn staggers(
        &mut self,
        car: &Car,
        target: &Seen,
        (other, second): (&Other, bool),
        input: &mut DriverInput,
    ) {
        let at = car.body.position.xz();
        let speed = car.forward_speed();
        let theirs = target.car.velocity.length();
        let first = other.at.distance(target.car.at);
        let gap = at.distance(target.car.at) - first;
        let closing = other.velocity.length() + theirs;
        let short = (APART * closing).clamp(LEAST, MOST) - gap;
        let time = (first / closing - 0.3).max(0.6);
        let most = if short > 0.0 {
            (other.velocity.length() - short / time).max(3.0)
        } else {
            f32::INFINITY
        };
        if second && let Some(aim) = self.other_side(at, speed, other) {
            let pose = Pose::of(car);
            let shape = Shape::of(&car.setup, super::roam::wet_of(car));
            let was = input.throttle;
            let most = most.min(speed + 10.0);
            if self.straight_at(car, (&pose, &shape), aim, most, input) {
                input.throttle = input.throttle.min(was.max(0.3));
            }
        }
        if speed > most {
            (input.throttle, input.brake) = (0.0, ((speed - most) * 0.3).min(1.0));
        }
    }

    /// Where on the road ahead it's beside `other`'s way: the side of its middle that one leaves free.
    fn other_side(&self, at: Vec2, speed: f32, other: &Other) -> Option<Vec2> {
        let net = self.roam.net();
        let beside = (net.near(at, 12.0).into_iter())
            .filter(|b| net.core(b.on.stretch))
            .min_by(|a, b| a.off.total_cmp(&b.off))?;
        let stretch = &net.graph.stretches[beside.on.stretch as usize];
        let way = stretch.way(beside.on.s);
        let along = if way.dot(other.velocity) > 0.0 {
            1.0
        } else {
            -1.0
        };
        let there = |ahead: f32| {
            let s = beside.on.s + along * ahead;
            let on = OnRoad {
                stretch: beside.on.stretch,
                s,
            };
            (0.0..=stretch.length()).contains(&s).then_some(on)
        };
        let ahead = there(8.0 + 0.6 * speed)?;
        let width = net.width(ahead);
        let straight = there(30.0).is_none_or(|on| stretch.way(on.s).dot(way) > STRAIGHT);
        if width < SIDES || !straight {
            return None;
        }
        let theirs = net.near(other.at, 12.0);
        let theirs = theirs.iter().min_by(|a, b| a.off.total_cmp(&b.off))?;
        let left = way.perp();
        let off = (other.at - net.point(theirs.on)).dot(left);
        // (That one in the middle: the side it's on itself.)
        let off = if off.abs() > 0.3 {
            off
        } else {
            -(at - net.point(beside.on)).dot(left)
        };
        let side = if off > 0.0 { -1.0 } else { 1.0 };
        let left = stretch.way(ahead.s).perp();
        Some(net.point(ahead) + left * side * width / 4.0)
    }
}
