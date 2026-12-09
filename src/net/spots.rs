//! Where the server puts cars in the lanes: a joining player's by the spawn point
//! (`join_spot`), an event's players' by its marker (`lane_spots`).

use bevy::prelude::*;

use super::protocol::PlayerId;
use crate::terrain::{Spawn, Terrain};
use crate::traffic::network::{Leg, Network};

/// Spots for joining cars in the lanes near the spawn point: how many, at least how far
/// apart, and within how far of it (m).
const SPOTS: usize = 16;
const SPACING: f32 = 15.0;
pub const SPOT_RANGE: f32 = 400.0;

/// Where player `you` starts on joining a server whose players start at `spawn`: a lane
/// spot near it by their number.
pub fn join_spot(
    terrain: &Terrain,
    network: &Network,
    spawn: &Spawn,
    you: PlayerId,
) -> Option<(Vec2, f32)> {
    let (start, _) = terrain.road_spawns(spawn, 1, 0.0)[0];
    let spots = lane_spots(network, start, SPOT_RANGE, SPOTS);
    spots.get(you as usize % spots.len().max(1)).copied()
}

/// Up to `count` places in the lanes (not on bridges or single-lane roads), facing the way
/// they may be driven, within `range` of `start`, nearest
/// first, at least `SPACING` apart, as (position in xz, yaw facing along the lane): for
/// joining cars by the spawn point, and for an event's players by its marker.
pub fn lane_spots(network: &Network, start: Vec2, range: f32, count: usize) -> Vec<(Vec2, f32)> {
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
                    candidates.push((p, (-d.x).atan2(-d.y)));
                }
                s += SPACING;
            }
        }
    }
    candidates.sort_by(|a, b| a.0.distance(start).total_cmp(&b.0.distance(start)));
    let mut spots: Vec<(Vec2, f32)> = Vec::new();
    for spot in candidates {
        if spots.len() < count && spots.iter().all(|s| s.0.distance(spot.0) >= SPACING) {
            spots.push(spot);
        }
    }
    spots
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
}
