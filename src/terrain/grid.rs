//! The chunk grid's shared rules: how far chunks may lie from the frame's centre, and the
//! distance from a point to the nearest chunk that's out (the map's edge: barricades, the
//! rescue line, the set-down limit, traffic's end). The game's terrain
//! (`Terrain::edge_distance`) and the map editor's chunk view (`Chunks::distance_out`)
//! both measure with `distance_out`, so the edge the tool shows is the game's.

use bevy::prelude::*;

/// Chunks must lie within this far of the frame's centre along x and z (m): past that
/// `f32` positions get too coarse for the physics at walking pace.
pub const MOST_REACH: f32 = 16_000.0;

/// How far `distance_out` looks, in chunks (beyond it the distance is capped at this many
/// chunk sides): enough, with 96 m chunks, for the barricades' line, the traffic's end inside
/// it (`format::edge`) and the few metres more some ask for beside that. The bake's too (`format.rs`).
pub use super::format::LOOK;

/// How far `p` is from the nearest chunk that's out (m; 0 in one), up to `LOOK` chunks
/// (farther is reported as that), on the grid whose chunk (0, 0) has its corner at
/// `origin`, chunks `side` across; `has` says whether a chunk is in. Exact: the distance
/// to the nearest out chunk's square.
pub fn distance_out(origin: Vec2, side: f32, has: impl Fn(IVec2) -> bool, p: Vec2) -> f32 {
    let at = ((p - origin) / side).floor().as_ivec2();
    if !has(at) {
        return 0.0;
    }
    let mut nearest = LOOK as f32 * side;
    for dz in -LOOK..=LOOK {
        for dx in -LOOK..=LOOK {
            let c = at + IVec2::new(dx, dz);
            if !has(c) {
                let lo = origin + c.as_vec2() * side;
                let hi = lo + side;
                nearest = nearest.min((lo - p).max(p - hi).max(Vec2::ZERO).length());
            }
        }
    }
    nearest
}
