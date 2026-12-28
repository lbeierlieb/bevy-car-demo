//! Broken-down cars on the motorway's hard shoulder (to make the world livelier; the
//! numbers are guesses): now and then (`due`: in some of the `WINDOW`s, by a hash of the
//! window, never the spawner's `Rng` numbers; one a window, round the first player near
//! the motorway then) a car stands on a carriageway's hard shoulder (`place`: the shoulder's
//! middle, `Layout::shoulder_place`, where no merge or exit lane takes its place near),
//! its hazards on and its engine off, out of everyone's sight as any car appears
//! (`spawn::Around::break_down`). It's a `TrafficCar` without a driver (`broken`): sent
//! like any car, so players' cars meet it on the server and in their prediction as any
//! traffic car (a knock crashes it, and it's a wreck from then on). It stands still (no
//! `tumble`) until everyone's left it behind (`DESPAWN`). It isn't counted in the roads'
//! density, and there's at most one round a player.
//!
//! Traffic ignores the shoulder (it holds no one), but a driver in the right-hand lane
//! seeing one ahead (`ahead`, within `SEE`) moves left if it may (a bias on MOBIL's
//! gain, `MOVE_OVER`, and not back right before it's past), else passes it no faster than
//! `PASS` (`drive`).

use super::*;

/// A car breaks down in a window this long (s) with this chance (one a window, so a few
/// an hour for a player on the motorway); `populate` tries every `TRIES` (s).
const WINDOW: f64 = 900.0;
const CHANCE: f32 = 0.6;
pub(super) const TRIES: f64 = 5.0;
/// The shoulder is open (no merge or exit lane in its place, nor opening) this far
/// behind the car and ahead of it (m).
const OPEN_BEHIND: f32 = 150.0;
const OPEN_AHEAD: f32 = 80.0;
/// Where the car's middle is to the through lane's right (m): the shoulder, not a lane.
const SHOULDER: (f32, f32) = (2.6, 5.0);
/// A driver in the right-hand lane sees one this far ahead (m), wants to move left for
/// it as if that gained it this much (m/s²), and passes it no faster than this (m/s).
pub(super) const SEE: f32 = 250.0;
pub(super) const MOVE_OVER: f32 = 1.0;
pub(super) const PASS: f32 = 80.0 / 3.6;

/// The window `time` (s) is in, if a car breaks down in it.
pub(super) fn due(time: f64) -> Option<u32> {
    let window = (time / WINDOW).floor() as u32;
    (crate::terrain::hash(window.wrapping_mul(0x2c1b_3c6d) ^ 0x5bd1_e995) < CHANCE)
        .then_some(window)
}

/// Whether a car may break down `s` along `leg`'s lane by what the network says (cheap):
/// a carriageway's, off any bridge, with the shoulder open around.
pub(super) fn may(network: &Network, leg: Leg, s: f32) -> bool {
    let edge = &network.edges[leg.edge as usize];
    let length = network.lane(leg).length();
    edge.carriageway
        && !edge.bridge
        && s > OPEN_BEHIND
        && s + OPEN_AHEAD < length
        && (0..=10).all(|k| {
            let x = s - OPEN_BEHIND + (OPEN_BEHIND + OPEN_AHEAD) * k as f32 / 10.0;
            network.across(leg, x).open < 0.01
        })
}

/// Where a car broken down `s` along the carriageway leg `leg`'s lane stands: its middle
/// on the hard shoulder (`Layout::shoulder_place`) and the way it faces. None where
/// there's no shoulder there, or it's not where it should be beside the through lane.
pub(super) fn place(
    (network, terrain): (&Network, &Terrain),
    leg: Leg,
    s: f32,
) -> Option<(Vec2, Vec2)> {
    let edge = &network.edges[leg.edge as usize];
    let road = &terrain.roads[edge.road as usize];
    if !road.shoulder || road.points.len() < 2 {
        return None;
    }
    let lane = network.lane(leg);
    let t = (s / lane.length().max(1e-3)).clamp(0.0, 1.0);
    let t = if leg.forward { t } else { 1.0 - t };
    let along = edge.along[0] + (edge.along[1] - edge.along[0]) * t;
    let i = (road.along.partition_point(|&a| a <= along)).clamp(1, road.points.len() - 1) - 1;
    let (a, b) = (road.points[i], road.points[i + 1]);
    let span = (road.along[i + 1] - road.along[i]).max(1e-6);
    let point = a.lerp(b, ((along - road.along[i]) / span).clamp(0.0, 1.0));
    let layout = crate::lanes::Layouts::one(terrain, edge.road as usize);
    let shoulder = layout.shoulder_place(road, along)?;
    // (Right of the centreline as seen along the points.)
    let d = (b - a).normalize_or_zero();
    let middle = point + shoulder * Vec2::new(-d.y, d.x);
    let (through, direction) = (lane.point(s), lane.direction(s));
    let right = -overtaking::left(direction).dot(middle - through);
    ((SHOULDER.0..SHOULDER.1).contains(&right) && terrain.set_down_inside(middle))
        .then_some((middle, direction))
}

impl TrafficCar {
    /// A car of `chassis` and `paint` (in `catalogue`) broken down with its middle at
    /// `middle`, facing `direction`: no driver, standing.
    pub(super) fn broken_down(
        (catalogue, terrain): (&Shared, &Terrain),
        (chassis, paint): (usize, usize),
        (middle, direction): (Vec2, Vec2),
    ) -> Self {
        let mut car = Self::parked(catalogue, chassis, paint);
        let half = car.wheels.wheelbase / 2.0;
        car.body.position.y = f32::NEG_INFINITY;
        car.place(
            terrain,
            middle + direction * half,
            middle - direction * half,
            0.0,
            0.0,
        );
        car.broken = true;
        car
    }
}

/// How far ahead along `direction` from `point` (a driver's through lane `along` its
/// `path`, `me` among `vehicles`) the nearest car broken down on the shoulder to its right is, from its
/// length behind to `SEE` ahead (m).
pub(super) fn ahead(
    vehicles: &[Vehicle],
    me: usize,
    (path, along): (&Path, f32),
    (point, direction): (Vec2, Vec2),
) -> Option<f32> {
    let behind = -2.0 * vehicles[me].half_length;
    (vehicles.iter())
        .filter(|other| other.broken && other.realm == vehicles[me].realm)
        .filter_map(|other| {
            let to = other.at - point;
            let (x, right) = (to.dot(direction), -overtaking::left(direction).dot(to));
            (x > behind
                && x < SEE
                && (1.5..7.0).contains(&right)
                && other.on(path.height(along + x)))
            .then_some(x)
        })
        .min_by(f32::total_cmp)
}
