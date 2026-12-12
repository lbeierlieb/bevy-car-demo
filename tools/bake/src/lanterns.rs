//! Street lanterns: along village roads (roads for cars
//! of class primary to living street, with built-up land beside them and a building
//! near), every `SPACING`
//! (hashed per gap from the road's index), on one side (hashed per road; the other where
//! nothing fits), on the verge `OFF_ROAD` off the road's edge or just behind its
//! sidewalk. A lantern keeps clear of drives' mouths, gates and paths (`CLEAR`, as step 3
//! must), junctions (`JUNCTION`), races' grids and checkpoints (`RACE`), other roads, waterways, fences, houses, the gardens'
//! things and trees, and of other lanterns (`APART`). The game draws them (`src/lanterns.rs`), makes
//! their poles solid and lights the nearest at night.

use std::collections::HashMap;

use crate::Point;
use crate::fences::Fence;
use crate::format::class;
use crate::gardens::{Index, Plant, PlantKind, add, roll, scale, to_segment};
use crate::plots::{CORNER_ROOM, Drive, DriveIndex, Map, OFF_ROAD, thickness};
use crate::things::Thing;

/// A street lantern: its pole's foot and which way its arm reaches (radians from +x
/// towards +z: over the road).
#[derive(Clone, Copy, Debug)]
pub struct Lantern {
    pub at: Point,
    pub angle: f64,
}

impl Lantern {
    /// Its pole's corners (for the open country's keep-outs).
    pub fn corners(&self) -> Vec<Point> {
        [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)]
            .iter()
            .map(|&(i, j)| (self.at.0 + i * POLE, self.at.1 + j * POLE))
            .collect()
    }
}

/// Lanterns this far apart along a road, plus up to `SPACING_MORE` by hash (m).
const SPACING: f64 = 30.0;
const SPACING_MORE: f64 = 10.0;
/// A pole's half side (m; its solid box), and how far off a sidewalk's outer edge it
/// stands.
pub const POLE: f64 = 0.15;
const BEHIND_SIDEWALK: f64 = 0.55 + POLE;
/// Room kept from drives, paths and gates (m): what's put along the streets keeps clear
/// of them.
const CLEAR: f64 = 3.0;
/// Room kept from fences' sides, houses, things' reach, trees (m).
const ROOM: f64 = 0.4;
/// No lantern this near another road for cars than its own (m): at junctions racing
/// lines cut across the verges.
const JUNCTION: f64 = 8.0;
/// No lantern this near a race's grid spot, checkpoint or drag strip's start (m): racers
/// start side by side and cut across there.
const RACE: f64 = 12.0;
/// No lantern this near another (m).
const APART: f64 = 20.0;
/// How far along the road from its spot a lantern may move to fit (m).
const SHIFT: f64 = 6.0;
/// Built-up land this far beside the road makes it a village road (m), with a building
/// within `BUILT` (m) of the spot.
const BESIDE: f64 = 10.0;
const BUILT: f64 = 50.0;

/// The lanterns along `map`'s village roads.
pub fn lanterns(
    map: &Map,
    drives: &[Drive],
    gates: &[Point],
    fences: &[Fence],
    things: &[Thing],
    plants: &[Plant],
    races: &[Point],
) -> Vec<Lantern> {
    let drive_index = DriveIndex::new(drives);
    let fence_index =
        Index::new((fences.iter().enumerate()).map(|(k, f)| (k, f.points.as_slice(), false)));
    // Points with the room they keep: gates, things, trees.
    let mut taken = Cells::default();
    for &g in gates {
        taken.add(g, CLEAR);
    }
    for &r in races {
        taken.add(r, RACE);
    }
    for t in things {
        taken.add(t.at, crate::format::thing::REACH[t.kind as usize] + ROOM);
    }
    for p in plants.iter().filter(|p| p.kind != PlantKind::Bush) {
        taken.add(p.at, 1.0 + ROOM);
    }
    let mut placed: Vec<Lantern> = Vec::new();
    let mut lanterns_near = Cells::default();
    let fits = |p: Point, taken: &Cells, lanterns_near: &Cells| -> bool {
        !map.near_road(p, 2.0 * POLE)
            && !map.on_corner(p, CORNER_ROOM)
            && !drive_index.near(drives, p, CLEAR)
            && map.house_at(p, ROOM + POLE, |_| false).is_none()
            && taken.free(p, POLE)
            && lanterns_near.free(p, 0.0)
            && !matches!((map.land)(p), class::WATER)
            && !map.near_water(p, ROOM + POLE)
            && (fence_index.near(p).iter()).all(|&(f, i)| {
                let fence = &fences[f];
                to_segment(p, fence.points[i], fence.points[i + 1])
                    > thickness(fence.kind) / 2.0 + ROOM + POLE
            })
    };
    // Buildings' middles, to find whether any is near.
    let mut buildings: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
    for h in map.houses {
        let n = h.outline.len().max(1) as f64;
        let m = h
            .outline
            .iter()
            .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        buildings.entry(Cells::cell(m)).or_default().push(m);
    }
    let built = |p: Point| {
        let (cx, cz) = Cells::cell(p);
        (cx - 4..=cx + 4).any(|x| {
            (cz - 4..=cz + 4).any(|z| {
                (buildings.get(&(x, z)).into_iter().flatten())
                    .any(|b| (b.0 - p.0).hypot(b.1 - p.1) < BUILT)
            })
        })
    };
    let village = |p: Point| {
        matches!(
            (map.land)(p),
            class::RESIDENTIAL | class::LAWN | class::YARD
        )
    };
    for (r, road) in map.roads.iter().enumerate() {
        let lit = road.drivable()
            && !road.path
            && !road.bridge
            && !road.aisle
            && !road.raised
            && !map.driveways[r]
            && (2..=7).contains(&road.facts.class);
        if !lit || road.points.len() < 2 {
            continue;
        }
        // Arc lengths of the points.
        let mut along = vec![0.0];
        for w in road.points.windows(2) {
            along.push(along.last().unwrap() + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
        }
        let total = *along.last().unwrap();
        // The centreline's point, its unit left and the road's half width at `t`.
        let at = |t: f64| -> (Point, Point, f64) {
            let i = along.partition_point(|&a| a <= t).clamp(1, along.len() - 1) - 1;
            let (a, b) = (road.points[i], road.points[i + 1]);
            let len = (along[i + 1] - along[i]).max(1e-9);
            let f = ((t - along[i]) / len).clamp(0.0, 1.0);
            let dir = ((b.0 - a.0) / len, (b.1 - a.1) / len);
            let w = road.widths[i] + (road.widths[i + 1] - road.widths[i]) * f;
            (
                add(a, scale((b.0 - a.0, b.1 - a.1), f)),
                (-dir.1, dir.0),
                w / 2.0,
            )
        };
        let id = r as u64 ^ 0x1a77_e5c0;
        let first_side = if roll(id, 1) < 0.5 { 1.0 } else { -1.0 };
        let mut t = SPACING_MORE * roll(id, 2) + SPACING / 2.0;
        let mut gap = 0u64;
        while t < total - SPACING / 4.0 {
            let mut done = None;
            'spot: for k in 0..=(2.0 * SHIFT) as i64 {
                // 0, +1, -1, +2, -2 … metres from the spot.
                let shift = if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 } as f64;
                let u = t + shift;
                if u <= 0.0 || u >= total {
                    continue;
                }
                let (centre, left, half) = at(u);
                for side in [first_side, -first_side] {
                    let normal = scale(left, side);
                    if !village(add(centre, scale(normal, half + BESIDE))) || !built(centre) {
                        continue;
                    }
                    // Past a sidewalk on this side if there is one.
                    let mut out = half;
                    while out < half + 6.0
                        && map
                            .road_at(add(centre, scale(normal, out + 0.05)), 0.0, usize::MAX)
                            .is_some()
                    {
                        out += 0.1;
                    }
                    let off = if out > half + 0.3 {
                        (half + OFF_ROAD + POLE).max(out + BEHIND_SIDEWALK)
                    } else {
                        half + OFF_ROAD + POLE
                    };
                    let p = add(centre, scale(normal, off));
                    if fits(p, &taken, &lanterns_near) && !map.street_near(p, JUNCTION, r) {
                        let arm = scale(normal, -1.0);
                        done = Some(Lantern {
                            at: p,
                            angle: arm.1.atan2(arm.0),
                        });
                        break 'spot;
                    }
                }
            }
            if let Some(lantern) = done {
                lanterns_near.add(lantern.at, APART);
                placed.push(lantern);
            }
            gap += 1;
            t += SPACING + SPACING_MORE * roll(id, 10 + gap);
        }
    }
    placed
}

/// Points with the room each keeps, in cells.
#[derive(Default)]
struct Cells(HashMap<(i64, i64), Vec<(Point, f64)>>);

impl Cells {
    const CELL: f64 = 16.0;

    fn cell(p: Point) -> (i64, i64) {
        (
            (p.0 / Self::CELL).floor() as i64,
            (p.1 / Self::CELL).floor() as i64,
        )
    }

    fn add(&mut self, p: Point, room: f64) {
        self.0.entry(Self::cell(p)).or_default().push((p, room));
    }

    /// Whether something keeping `room` may be at `p` (rooms together at most twice `CELL`).
    fn free(&self, p: Point, room: f64) -> bool {
        let (cx, cz) = Self::cell(p);
        (cx - 2..=cx + 2).all(|x| {
            (cz - 2..=cz + 2).all(|z| {
                (self.0.get(&(x, z)).into_iter().flatten())
                    .all(|&(q, r)| (q.0 - p.0).hypot(q.1 - p.1) >= r + room)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gardens::House;
    use crate::plots::{Map, plots};
    use crate::roads::{Road, RoadKind};

    /// A village street with houses on one side: lanterns 30–40 m apart, off the road's
    /// edge by `OFF_ROAD` at least, clear of the drives and gates.
    #[test]
    fn lanterns_line_a_village_street_clear_of_drives_and_gates() {
        let outlines: Vec<[Point; 4]> = (0..8)
            .map(|k| {
                let x = k as f64 * 22.0;
                [(x, 8.0), (x + 10.0, 8.0), (x + 10.0, 17.0), (x, 17.0)]
            })
            .collect();
        let houses: Vec<House> = (outlines.iter().enumerate())
            .map(|(k, o)| House {
                id: 500 + k as u64,
                outline: o,
                kind: 0,
                may: true,
                front: Some((0.0, -1.0)),
            })
            .collect();
        let way: Vec<(i64, Point)> = (0..=200)
            .map(|i| (i as i64 + 1, (i as f64 - 10.0, 0.0)))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        road.facts.class = 6;
        let roads = [road];
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&houses, &roads, &[false], &[], &[], &land);
        let plots = plots(&map);
        let drives: Vec<Drive> = plots.drives.iter().chain(&plots.paths).copied().collect();
        let made = lanterns(&map, &drives, &plots.gates, &plots.fences, &[], &[], &[]);
        assert!((3..=7).contains(&made.len()), "{} lanterns", made.len());
        for (i, l) in made.iter().enumerate() {
            assert!(
                l.at.1.abs() >= 3.0 + OFF_ROAD,
                "{l:?} on the verge's road side"
            );
            for d in &drives {
                assert!(d.distance(l.at) >= CLEAR - 1e-6, "{l:?} by a drive or path");
            }
            for g in &plots.gates {
                assert!((g.0 - l.at.0).hypot(g.1 - l.at.1) >= CLEAR - 1e-6);
            }
            if let Some(next) = made.get(i + 1) {
                assert!((next.at.0 - l.at.0).abs() >= APART, "{l:?} and {next:?}");
            }
        }
    }
}
