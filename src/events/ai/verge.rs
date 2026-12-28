//! The ground beside a course's road that the AI drivers' racing line may use: at each
//! point of the road's centre line, how far past the road's edge either side a car can
//! drive, found by walking out across the road from its edge over the map's ground
//! (`Terrain::ground`) until it stops being drivable: water or woods, a kerb (a step
//! onto paving), a bank or a ditch (the ground's height across and along), the map's end.
//! The few centimetres' step where the land meets a road's edge is driven over. What stands
//! there (houses, trees, fences, barriers) isn't looked at here: the line's `clear` keeps
//! off those.

use bevy::prelude::*;

use crate::physics::surface::Surface;
use crate::terrain::Terrain;

/// The walk goes out this far past the road's edge (m; under the gates' reach past it,
/// so a line on the verge passes every gate), a sample every `STEP` (m).
const REACH: f32 = 4.5;
const STEP: f32 = 0.5;
/// Drivable ground rises or falls across at most this much per metre from one sample to
/// the next, its slope changes by at most `BREAK` between them (a ditch's edge, the top
/// or foot of a bank), and it is within `BUMP` (m) of the ground halfway between the
/// points before and after along the road (a hump or hole). Onto paving (a sidewalk, a
/// cycle track) it steps no more than `KERB` (m).
const SLOPE: f32 = 0.25;
const BREAK: f32 = 0.25;
const BUMP: f32 = 0.1;
const KERB: f32 = 0.05;
/// The walk begins this far inside the road's edge (m), on the road.
const INSIDE: f32 = 0.25;
/// A point's verge is the least of those of the points this many before and after it.
const NEAR: usize = 2;

/// How far past the road's edge the ground is drivable at each point of a centre line,
/// right and left (m).
pub struct Verges {
    pub right: Vec<f32>,
    pub left: Vec<f32>,
}

/// Whether a car's wheel may be on `surface` off the road.
pub(super) fn drivable(surface: Surface) -> bool {
    !matches!(surface, Surface::Water | Surface::Forest)
}

/// Whether `surface` is laid (a sidewalk's slabs, a cycle track's or a road's asphalt).
pub(super) fn laid(surface: Surface) -> bool {
    matches!(surface, Surface::Asphalt | Surface::Cobbles)
}

/// The verges along `centre` (the road's centre line, its width `road` at each point; the
/// points' `normals` point left), on `terrain`, at the points that are `wanted` (none at
/// the others).
pub fn beside(
    centre: &[Vec2],
    normals: &[Vec2],
    road: &[f32],
    wanted: &[bool],
    looped: bool,
    terrain: &Terrain,
) -> Verges {
    let n = centre.len();
    let samples = (REACH / STEP) as usize;
    let at = |i: isize| {
        if looped {
            Some(i.rem_euclid(n as isize) as usize)
        } else {
            (i >= 0 && i < n as isize).then_some(i as usize)
        }
    };
    // (Walked at a wanted point's neighbours too: it's compared with them.)
    let near = NEAR as isize + 1;
    let walked = |i: usize| {
        (-near..=near)
            .filter_map(|k| at(i as isize + k))
            .any(|k| wanted[k])
    };
    // The ground's height at each sample out from the edge, per side (right, left), and
    // how many of them are drivable ground going out.
    let mut heights = vec![[f32::NAN; 2]; n * samples];
    let mut reach = vec![[0usize; 2]; n];
    let mut level = f32::NEG_INFINITY;
    for i in 0..n {
        let (c, normal) = (centre[i], normals[i]);
        level = terrain.ground(c.x, c.y, level + 0.5).height;
        if !walked(i) {
            continue;
        }
        for (side, sign) in [-1.0f32, 1.0].into_iter().enumerate() {
            let at = |d: f32| c + normal * sign * d;
            let edge = road[i] / 2.0;
            let ground = |d: f32, y: f32| {
                let p = at(d);
                terrain.ground(p.x, p.y, y + 0.5)
            };
            // Two samples on the road, then out.
            let mut before = ground(edge - INSIDE - STEP, level).height;
            let mut last = ground(edge - INSIDE, level).height;
            let mut count = 0;
            for j in 0..samples {
                let d = edge - INSIDE + (j + 1) as f32 * STEP;
                let p = at(d);
                if !terrain.has(p.x, p.y) {
                    break;
                }
                let here = ground(d, last);
                let rise = here.height - last;
                if !drivable(here.surface)
                    || (laid(here.surface) && rise.abs() > KERB)
                    || rise.abs() > SLOPE * STEP
                    || (rise - (last - before)).abs() > BREAK * STEP
                {
                    break;
                }
                heights[i * samples + j][side] = here.height;
                (before, last) = (last, here.height);
                count = j + 1;
            }
            reach[i][side] = count;
        }
    }
    // No humps or holes along the road: each sample against its neighbours' along it.
    let mut smooth = reach.clone();
    for i in 0..n {
        let (Some(a), Some(b)) = (at(i as isize - 1), at(i as isize + 1)) else {
            continue;
        };
        for side in 0..2 {
            for j in 0..reach[i][side] {
                let (ha, h, hb) = (
                    heights[a * samples + j][side],
                    heights[i * samples + j][side],
                    heights[b * samples + j][side],
                );
                // (Past a neighbour's reach: nothing to compare with there, and the least
                // of the neighbours' reaches is taken below anyway.)
                if ha.is_nan() || hb.is_nan() {
                    break;
                }
                if (h - (ha + hb) / 2.0).abs() > BUMP {
                    smooth[i][side] = j;
                    break;
                }
            }
        }
    }
    let least = |i: usize, side: usize| {
        (-(NEAR as isize)..=NEAR as isize)
            .filter_map(|k| at(i as isize + k))
            .map(|k| smooth[k][side])
            .min()
            .unwrap_or(0)
    };
    let metres = |count: usize| {
        if count == 0 {
            0.0
        } else {
            count as f32 * STEP - INSIDE
        }
    };
    let verge = |side: usize| {
        (0..n)
            .map(|i| {
                if wanted[i] {
                    metres(least(i, side))
                } else {
                    0.0
                }
            })
            .collect()
    };
    Verges {
        right: verge(0),
        left: verge(1),
    }
}
