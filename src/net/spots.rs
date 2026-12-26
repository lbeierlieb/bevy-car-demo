//! Where the server puts cars: a joining player's by the spawn point (`join_spot`), an
//! event's players' by its marker (`car_spots`, `lane_spots`), in the lanes or on a
//! parking lot, whichever is nearer.

use crate::maths;
use bevy::prelude::*;

use super::protocol::PlayerId;
use crate::terrain::{Spawn, Terrain};
use crate::traffic::network::{Leg, Network};

/// Spots for joining cars near the spawn point: how many, at least how far apart in the
/// lanes, and within how far of it (m).
const SPOTS: usize = 16;
const SPACING: f32 = 15.0;
pub const SPOT_RANGE: f32 = 400.0;

/// Where player `you` starts on joining a server whose players start at `spawn`: a spot
/// near it (`car_spots`, clear of the `markers`) by their number, else on the road nearest
/// it; none only on a map without roads.
pub fn join_spot(
    terrain: &Terrain,
    network: &Network,
    spawn: &Spawn,
    markers: &[Vec2],
    you: PlayerId,
) -> Option<(Vec2, f32)> {
    let mut spots = car_spots(terrain, network, spawn.at, SPOT_RANGE, SPOTS, markers);
    if spots.is_empty() {
        // (A spawn point far from any road: by the road nearest it.)
        let start = *terrain.road_spawns(spawn, 1, 0.0).first()?;
        spots = car_spots(terrain, network, start.0, SPOT_RANGE, SPOTS, markers);
        if spots.is_empty() {
            return Some(start);
        }
    }
    spots.get(you as usize % spots.len()).copied()
}

/// Up to `count` places for cars within `range` of `at`, nearest it first, as (position
/// in xz, yaw): in the lanes (as `lane_spots`) and on the parking lots
/// (`Terrain::lot_spots`, each lot's lined up on `at`), whichever are nearer; none within
/// `MARKER_CLEAR` of a shop's or event's marker in `markers` (a car stopped there would
/// be a ghost waiting at it). Lane spots are `SPACING` from any other, a lot's its own
/// rows apart.
pub fn car_spots(
    terrain: &Terrain,
    network: &Network,
    at: Vec2,
    range: f32,
    count: usize,
    markers: &[Vec2],
) -> Vec<(Vec2, f32)> {
    let clear = |p: Vec2| markers.iter().all(|m| m.distance(p) >= MARKER_CLEAR);
    // (Whether on a lot.)
    let mut candidates: Vec<(Vec2, f32, bool)> = (lane_candidates(network, at, range))
        .into_iter()
        .filter(|(p, _)| clear(*p))
        .map(|(p, yaw)| (p, yaw, false))
        .collect();
    for lot in &terrain.lots {
        let (lo, hi) = lot.bounds();
        if at.clamp(lo, hi).distance(at) >= range {
            continue;
        }
        let spots = terrain.lot_spots(lot, at, clear);
        let near = spots.into_iter().filter(|(p, _)| p.distance(at) < range);
        candidates.extend(near.map(|(p, yaw)| (p, yaw, true)));
    }
    candidates.sort_by(|a, b| a.0.distance(at).total_cmp(&b.0.distance(at)));
    let mut spots: Vec<(Vec2, f32, bool)> = Vec::new();
    for spot in candidates {
        if spots.len() >= count {
            break;
        }
        let apart = |s: &(Vec2, f32, bool)| (s.2 && spot.2) || s.0.distance(spot.0) >= SPACING;
        if spots.iter().all(apart) {
            spots.push(spot);
        }
    }
    spots.into_iter().map(|(p, yaw, _)| (p, yaw)).collect()
}

/// A car is put no nearer a shop's or event's marker than this (m): farther than a car
/// stopped there counts as at it.
pub const MARKER_CLEAR: f32 = super::server::MARKER_LEAVE;

/// Up to `count` places in the lanes (not on bridges or single-lane roads), facing the way
/// they may be driven, within `range` of `start`, nearest
/// first, at least `SPACING` apart, as (position in xz, yaw facing along the lane): for
/// an event's players in Infected without a parking lot.
pub fn lane_spots(network: &Network, start: Vec2, range: f32, count: usize) -> Vec<(Vec2, f32)> {
    let mut spots: Vec<(Vec2, f32)> = Vec::new();
    for spot in lane_candidates(network, start, range) {
        if spots.len() < count && spots.iter().all(|s| s.0.distance(spot.0) >= SPACING) {
            spots.push(spot);
        }
    }
    spots
}

/// Every place in the lanes `lane_spots` may take, `SPACING` apart along each lane,
/// nearest `start` first.
fn lane_candidates(network: &Network, start: Vec2, range: f32) -> Vec<(Vec2, f32)> {
    let mut candidates = Vec::new();
    for (e, edge) in network.edges.iter().enumerate() {
        for forward in [true, false] {
            let leg = Leg {
                edge: e as u32,
                forward,
            };
            let lane = network.lane(leg);
            let mut s = SPACING / 2.0;
            while s < lane.length() && !edge.bridge && !edge.single && network.legal(leg) {
                let p = lane.point(s);
                if p.distance(start) < range {
                    let d = lane.direction(s);
                    candidates.push((p, maths::atan2(-d.x, -d.y)));
                }
                s += SPACING;
            }
        }
    }
    candidates.sort_by(|a, b| a.0.distance(start).total_cmp(&b.0.distance(start)));
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_cars_get_spots_of_their_own() {
        let terrain = Terrain::baked();
        let (start, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        let spots = lane_spots(&Network::new(&terrain), start, SPOT_RANGE, SPOTS);
        assert_eq!(spots.len(), SPOTS);
    }

    /// A spawn point on a parking lot (REWE Baunach's, by the races' and the car hunt's
    /// markers): the players start on the lot, nearest it first, not in the lanes of the
    /// road in front, each on a spot of their own, none on a marker; by a road (Gerach's
    /// default), in its lanes.
    #[test]
    fn joining_by_a_parking_lot_starts_on_it() {
        use crate::terrain::lots::{LOT_COLUMNS, LOT_IN};
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let markers = [Vec2::new(-73.0, 2290.0), Vec2::new(-87.0, 2286.0)];
        let spawn = Spawn {
            at: Vec2::new(-80.0, 2280.0),
            heading: None,
        };
        let lot = terrain.lot_at(spawn.at).expect("on the lot");
        let spots: Vec<(Vec2, f32)> = (0..SPOTS as PlayerId)
            .map(|you| join_spot(&terrain, &network, &spawn, &markers, you).unwrap())
            .collect();
        assert!(spots[0].0.distance(spawn.at) < 5.0, "{:?}", spots[0]);
        for (i, &(p, yaw)) in spots.iter().enumerate() {
            assert!(lot.depth(p) >= LOT_IN, "{p} off the lot");
            assert!(yaw.is_finite());
            for m in markers {
                assert!(m.distance(p) >= MARKER_CLEAR, "{p} by the marker {m}");
            }
            for &(q, _) in &spots[..i] {
                assert!(p.distance(q) >= LOT_COLUMNS - 0.01, "{p} by {q}");
            }
        }
        // By a road: in its lanes, as before.
        let (start, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        let first = join_spot(&terrain, &network, &Spawn::DEFAULT, &[], 0).unwrap();
        assert_eq!(
            first,
            lane_spots(&network, Spawn::DEFAULT.at, SPOT_RANGE, 1)[0]
        );
        assert!(terrain.lot_at(first.0).is_none());
        assert!(first.0.distance(start) < 30.0, "{first:?}");
    }

    /// A player has a place on any road: also where there's none in its lanes (a single
    /// lane), and where nothing lies behind the point nearest the spawn.
    #[test]
    fn joining_by_a_lone_narrow_road_starts_on_it() {
        let points = vec![Vec2::ZERO, Vec2::new(0.0, -50.0)];
        let class = crate::terrain::RoadClass::Other;
        for width in [3.0, 5.5] {
            let terrain = Terrain::flat().with_road(points.clone(), width, class, (1, 1));
            let network = Network::new(&terrain);
            let spawn = Spawn {
                at: Vec2::new(0.0, 20.0),
                heading: None,
            };
            for you in 0..3 {
                let spot = join_spot(&terrain, &network, &spawn, &[], you);
                let (p, _) = spot.expect("a place");
                assert!(
                    p.x.abs() < width / 2.0 && (-50.0..=0.0).contains(&p.y),
                    "{p}"
                );
            }
        }
    }
}
