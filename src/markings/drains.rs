//! Drain covers in the villages' streets: round manhole covers in a lane and gullies'
//! grates by the edge, flat paint on the ribbon like the markings (no bump, no draw call of
//! their own). By rule from the road alone: spaced along each, by a hash of its first point.

use bevy::prelude::*;

use super::{Houses, LIFT};
use crate::maths;
use crate::terrain::{FlatMesh, Road, RoadClass, RoadKind, Strip, Terrain, uncovered};

/// Manholes and gullies stand this far apart along a road (m), give or take `JITTER` of it.
const MANHOLES: f32 = 47.0;
const GULLIES: f32 = 31.0;
const JITTER: f32 = 0.3;
/// None this near a road's end or a line across it (m).
const CLEAR: f32 = 5.0;
/// A cover's radius; a grate's half length along the road and half width (m), and how far
/// its middle is from the road's edge.
const RADIUS: f32 = 0.32;
const GRATE: Vec2 = Vec2::new(0.25, 0.15);
const FROM_EDGE: f32 = 0.24;
/// None where the road is steeper than this over a cover.
const STEEPEST: f32 = 0.2;
/// Iron, its rim, the concrete a cover is filled with, a grate's slots (linear).
const IRON: [f32; 4] = [0.055, 0.052, 0.050, 1.0];
const RIM: [f32; 4] = [0.030, 0.029, 0.028, 1.0];
const CONCRETE: [f32; 4] = [0.105, 0.102, 0.096, 1.0];
const SLOT: [f32; 4] = [0.008, 0.008, 0.008, 1.0];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cover {
    along: f32,
    /// A manhole, this far right of the centreline (m); else a gully on that side's edge.
    manhole: bool,
    right: f32,
}

/// Every road's, sorted along it.
pub(super) struct Drains(Vec<Vec<Cover>>);

fn drained(road: &Road) -> bool {
    matches!(road.kind, RoadKind::Asphalt | RoadKind::Cobbles)
        && road.for_cars()
        && !road.raised
        && !road.aisle
        && !road.bridge
        && (RoadClass::Primary..=RoadClass::LivingStreet).contains(&road.class)
}

impl Drains {
    pub fn new(terrain: &Terrain, houses: &Houses) -> Self {
        let mut across: Vec<Vec<f32>> = vec![Vec::new(); terrain.roads.len()];
        for line in &terrain.junction_lines {
            across[line.road].push(line.along);
        }
        for zebra in &terrain.zebras {
            across[zebra.road].push(zebra.along);
        }
        let of = |(road, across): (&Road, &Vec<f32>)| {
            let total = road.along[road.along.len() - 1];
            let mut covers = Vec::new();
            if !drained(road) {
                return covers;
            }
            let id = (road.points[0] * 10.0).round().as_ivec2();
            let id = (id.x as u32).wrapping_mul(0x9e37_79b1) ^ id.y as u32;
            let roll = |salt: u32| {
                let mut h = id ^ salt.wrapping_mul(0x85eb_ca6b);
                h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
                h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
                (h ^ (h >> 15)) as f32 / u32::MAX as f32
            };
            for (manhole, apart) in [(true, MANHOLES), (false, GULLIES)] {
                let salt = if manhole { 1 } else { 100_000 };
                let count = (total / apart).ceil() as u32;
                for k in 0..count {
                    let off = 0.5 + JITTER * (2.0 * roll(salt + 4 * k) - 1.0);
                    let along = (k as f32 + off) * apart;
                    if along < CLEAR
                        || along > total - CLEAR
                        || across.iter().any(|a| (a - along).abs() < CLEAR)
                        || !houses.built_up(super::point_at(road, along))
                    {
                        continue;
                    }
                    let side = if roll(salt + 4 * k + 1) < 0.5 {
                        -1.0
                    } else {
                        1.0
                    };
                    let half = road.width_at(along) / 2.0;
                    let right = if manhole {
                        side * half * (0.15 + 0.45 * roll(salt + 4 * k + 2))
                    } else {
                        side * (half - FROM_EDGE)
                    };
                    covers.push(Cover {
                        along,
                        manhole,
                        right,
                    });
                }
            }
            covers.sort_by(|a, b| a.along.total_cmp(&b.along));
            covers
        };
        Self(terrain.roads.iter().zip(&across).map(of).collect())
    }

    /// Paints those whose middle is on a segment of a road's ribbon, on its rows as drawn.
    pub fn segment(
        &self,
        strip: &Strip,
        r: usize,
        rows: &[Vec<Vec3>],
        covered: &[Vec<Vec2>],
        mesh: &mut FlatMesh,
    ) {
        let Some(covers) = self.0.get(r).filter(|c| !c.is_empty()) else {
            return;
        };
        let (road, i, fine, across) = (strip.road, strip.i, strip.fine, strip.across);
        let (a0, a1) = (road.along[i], road.along[i + 1]);
        let first = covers.partition_point(|c| c.along < a0);
        for cover in covers[first..].iter().take_while(|c| c.along < a1) {
            // Wholly on its segment; on one too short for it there's none.
            let reach = if cover.manhole { RADIUS } else { GRATE.x } + 0.02;
            if a1 - a0 < 2.0 * reach {
                continue;
            }
            let along = cover.along.clamp(a0 + reach, a1 - reach);
            // The point `p.x` right of its middle and `p.y` on along, on the ribbon as drawn.
            let on_ribbon = |p: Vec2| {
                let t = along + p.y;
                let f = ((t - a0) / (a1 - a0) * fine as f32).clamp(0.0, fine as f32);
                let k = (f as usize).min(fine - 1);
                let u = (cover.right + p.x) / (road.width_at(t) / 2.0);
                let j = (u.clamp(-1.0, 1.0) + 1.0) / 2.0 * across as f32;
                let j0 = (j as usize).min(across - 1);
                let on = |k: usize| rows[k][j0].lerp(rows[k][j0 + 1], j - j0 as f32);
                on(k).lerp(on(k + 1), f - k as f32) + Vec3::Y * LIFT
            };
            // None where the ribbon is wrung (beside a steep bank).
            let (x, y) = if cover.manhole {
                (RADIUS, RADIUS)
            } else {
                (GRATE.y, GRATE.x)
            };
            let corners = [(-x, -y), (x, -y), (x, y), (-x, y)].map(|c| on_ribbon(c.into()).y);
            let (low, high) = (corners.iter()).fold((f32::MAX, f32::MIN), |(low, high), &h| {
                (low.min(h), high.max(h))
            });
            if high - low > STEEPEST * 2.0 * (x + y) {
                continue;
            }
            let mut quad = |q: [Vec2; 4], color: [f32; 4]| {
                let q = q.map(on_ribbon);
                for tri in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                    uncovered(tri, covered, |tri| mesh.triangle(tri, color));
                }
            };
            if cover.manhole {
                const SIDES: usize = 12;
                let at = |k: usize, r: f32| {
                    let a = k as f32 * std::f32::consts::TAU / SIDES as f32;
                    Vec2::new(maths::cos(a), maths::sin(a)) * r
                };
                // Rings side by side, nothing on top of another.
                for (outer, inner, color) in [
                    (RADIUS, RADIUS - 0.045, RIM),
                    (RADIUS - 0.045, RADIUS - 0.11, IRON),
                    (RADIUS - 0.11, 0.0, CONCRETE),
                ] {
                    for k in 0..SIDES {
                        quad(
                            [
                                at(k, outer),
                                at(k + 1, outer),
                                at(k + 1, inner),
                                at(k, inner),
                            ],
                            color,
                        );
                    }
                }
            } else {
                // Bars and slots across, inside a frame's two sides.
                const BARS: usize = 9;
                let x = GRATE.y - 0.03;
                for side in [-1.0, 1.0] {
                    let (lo, hi) = (side * x, side * GRATE.y);
                    quad(
                        [
                            Vec2::new(lo, -GRATE.x),
                            Vec2::new(hi, -GRATE.x),
                            Vec2::new(hi, GRATE.x),
                            Vec2::new(lo, GRATE.x),
                        ],
                        IRON,
                    );
                }
                for b in 0..BARS {
                    let y = |b: usize| GRATE.x * (2.0 * b as f32 / BARS as f32 - 1.0);
                    quad(
                        [
                            Vec2::new(-x, y(b)),
                            Vec2::new(x, y(b)),
                            Vec2::new(x, y(b + 1)),
                            Vec2::new(-x, y(b + 1)),
                        ],
                        if b % 2 == 0 { IRON } else { SLOT },
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerach's streets have some, all on their roads and clear of the lines across them.
    #[test]
    fn covers_lie_on_the_villages_streets() {
        let terrain = Terrain::baked();
        let drains = Drains::new(&terrain, &Houses::new(&terrain));
        let (mut manholes, mut gullies) = (0, 0);
        for (road, covers) in terrain.roads.iter().zip(&drains.0) {
            assert!(covers.is_sorted_by(|a, b| a.along <= b.along));
            for c in covers {
                let reach = if c.manhole { RADIUS } else { GRATE.y };
                assert!(c.right.abs() + reach <= road.width_at(c.along) / 2.0);
                if c.manhole {
                    manholes += 1;
                } else {
                    gullies += 1;
                }
            }
        }
        println!("{manholes} manhole covers, {gullies} gullies");
        assert!(manholes > 1000 && gullies > 1500);
    }
}
