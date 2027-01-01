//! Street lanterns: along village roads (roads for cars of class primary to living
//! street, with built-up land beside them and a building near), one where none of the
//! same street (ways running on into each other) stands within `SPACING` plus up to
//! `SPACING_MORE` (hashed per stretch from the road's first point, `point_id`), tried
//! every `ALONG` along the road, on one side (hashed per road; the other where nothing
//! fits), on the verge `OFF_ROAD` off the road's edge or just behind its sidewalk; where
//! a house stands at the verge, on its wall (a bracket, no pole: `WALL_REACH`). A second
//! pass puts one wherever none of the street is within `SPACING` still (the roads are
//! taken one by one, so a stretch between lanterns placed at both its ends could find
//! no room while it was due). Where the bake's front
//! fence or a border lines the verge the lantern stands in its line and the fence gets a
//! gap round the pole (`cut_gaps`); the map's barriers it keeps off. A lantern keeps
//! clear of drives' mouths, gates and paths (`CLEAR`), junctions (`JUNCTION`), races'
//! grids and checkpoints (`RACE`), other roads, waterways, houses, the gardens' things and
//! trees, and of other lanterns (`APART`). The game draws them (`src/lanterns.rs`), makes
//! their poles solid and lights the nearest at night.

use std::collections::HashMap;

use crate::Point;
use crate::fences::Fence;
use crate::format::class;
use crate::gardens::{Index, Plant, PlantKind, point_id, roll};
use crate::geometry::{add, scale, to_segment};
use crate::plots::{CORNER_ROOM, Drive, DriveIndex, Map, OFF_ROAD, thickness};
use crate::things::Thing;

/// A street lantern: its pole's foot and which way its arm reaches (radians from +x
/// towards +z: over the road).
#[derive(Clone, Copy, Debug)]
pub struct Lantern {
    pub at: Point,
    pub angle: f64,
    /// On a house's wall (a bracket, no pole): where a house stands at the verge.
    pub wall: bool,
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
/// No lantern this near another street than its own (m): at junctions racing lines cut
/// across the verges.
const JUNCTION: f64 = 8.0;
/// No lantern this near a race's grid spot, checkpoint or drag strip's start (m): racers
/// start side by side and cut across there.
const RACE: f64 = 12.0;
/// A lantern goes on a house's wall this far behind its pole's place at most (m).
const WALL_REACH: f64 = 3.0;
/// A gap in a fence of the bake's leaves this much room beside a pole (m).
const GAP: f64 = 0.15;
/// No lantern this near another (m).
const APART: f64 = 20.0;
/// Places for a lantern this far apart along a road (m).
const ALONG: f64 = 2.0;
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
    // Whether a lantern may stand at `p` but for a house there (`house` false: a house's
    // wall is no matter, it goes on it).
    let fits_but = |p: Point, taken: &Cells, lanterns_near: &Cells, house: bool| -> bool {
        !map.near_road(p, 2.0 * POLE)
            && !map.on_corner(p, CORNER_ROOM)
            && !drive_index.near(drives, p, CLEAR)
            && (!house || map.house_at(p, ROOM + POLE, |_| false).is_none())
            && taken.free(p, POLE)
            && lanterns_near.free(p, 0.0)
            && !matches!((map.land)(p), class::WATER)
            // (As far off a waterway as behind a sidewalk.)
            && !map.near_water(p, BEHIND_SIDEWALK)
            // (The map's barriers and the closed yards' walls; the bake's others get a gap:
            // `cut_gaps`.)
            && (fence_index.near(p).iter()).all(|&(f, i)| {
                let fence = &fences[f];
                fence.way == 0 && !fence.kind.yard()
                    || to_segment(p, fence.points[i], fence.points[i + 1])
                        > thickness(fence.kind) / 2.0 + ROOM + POLE
            })
    };
    let fits =
        |p: Point, taken: &Cells, lanterns_near: &Cells| fits_but(p, taken, lanterns_near, true);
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
    // Streets: roads that run on into each other are one (union of `runs_into`).
    let mut street: Vec<usize> = (0..map.roads.len()).collect();
    fn find(street: &mut [usize], r: usize) -> usize {
        let mut r = r;
        while street[r] != r {
            street[r] = street[street[r]];
            r = street[r];
        }
        r
    }
    for (r, road) in map.roads.iter().enumerate() {
        for &(o, _) in road.runs_into.iter().flatten() {
            let (a, b) = (find(&mut street, r), find(&mut street, o));
            street[a.max(b)] = a.min(b);
        }
    }
    let street: Vec<usize> = (0..map.roads.len()).map(|r| find(&mut street, r)).collect();
    // The lanterns placed, by street, to space them along it.
    let mut along_street = Cells::default();
    // Two passes: the second fills what's still dark, where a street's roads, taken one
    // by one, left a stretch between lanterns placed at its ends with no room free
    // (drives both sides) while it was due.
    for pass in 0..2 {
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
            let id = point_id(road.points[0]) ^ 0x1a77_e5c0;
            let first_side = if roll(id, 1) < 0.5 { 1.0 } else { -1.0 };
            // Every `ALONG` along the road, a lantern where none stands within the spacing
            // (hashed per stretch): so ways of a street run on and short ones get theirs.
            let mut t = ALONG / 2.0;
            while t < total {
                let (centre, left, half) = at(t);
                let stretch = (t / (SPACING + SPACING_MORE)) as u64;
                let want = if pass == 0 {
                    SPACING + SPACING_MORE * roll(id, 10 + stretch)
                } else {
                    SPACING
                };
                if !along_street.none_within_of(centre, want, street[r]) {
                    t += ALONG;
                    continue;
                }
                for side in [first_side, -first_side] {
                    let normal = scale(left, side);
                    if !village(add(centre, scale(normal, half + BESIDE))) || !built(centre) {
                        continue;
                    }
                    // Past a sidewalk on this side if there is one.
                    let mut out = half;
                    while out < half + 6.0
                        && (map.road_at(add(centre, scale(normal, out + 0.05)), 0.0, usize::MAX))
                            .is_some()
                    {
                        out += 0.1;
                    }
                    let off = if out > half + 0.3 {
                        (half + OFF_ROAD + POLE + 0.1).max(out + BEHIND_SIDEWALK)
                    } else {
                        half + OFF_ROAD + POLE + 0.1
                    };
                    let p = add(centre, scale(normal, off));
                    if map.junction_near(p, JUNCTION, r) {
                        continue;
                    }
                    // A pole, or where a house stands at the verge a bracket on its wall.
                    let wall = || -> Option<Point> {
                        if !fits_but(p, &taken, &lanterns_near, false) {
                            return None;
                        }
                        let mut d = -POLE;
                        while d < WALL_REACH {
                            let w = add(p, scale(normal, d));
                            if map.house_at(w, 0.0, |_| false).is_some() {
                                return Some(add(p, scale(normal, d - 0.05)));
                            }
                            d += 0.05;
                        }
                        None
                    };
                    let spot = if fits(p, &taken, &lanterns_near) {
                        Some((p, false))
                    } else {
                        wall().map(|w| (w, true))
                    };
                    if let Some((at, wall)) = spot {
                        let arm = scale(normal, -1.0);
                        lanterns_near.add(at, APART);
                        along_street.add(at, street[r] as f64);
                        placed.push(Lantern {
                            at,
                            angle: arm.1.atan2(arm.0),
                            wall,
                        });
                        break;
                    }
                }
                t += ALONG;
            }
        }
    }
    placed
}

/// The lanterns' poles as `cut_gaps` takes them.
pub fn poles(lanterns: &[Lantern]) -> Vec<(Point, f64)> {
    (lanterns.iter().filter(|l| !l.wall))
        .map(|l| (l.at, POLE))
        .collect()
}

/// The bake's fences (`way` 0: plots' borders, front fences) with a gap where something
/// stands in their line (a lantern's pole, a wayside object: its middle and how far it
/// reaches, at most `Cells::CELL`): no piece of them within `GAP` of it.
pub fn cut_gaps(fences: Vec<Fence>, standing: &[(Point, f64)]) -> Vec<Fence> {
    let mut near: HashMap<(i64, i64), Vec<(Point, f64)>> = HashMap::new();
    for &(at, r) in standing {
        near.entry(Cells::cell(at)).or_default().push((at, r));
    }
    let standing_near = |p: Point| {
        let (cx, cz) = Cells::cell(p);
        (cx - 1..=cx + 1)
            .flat_map(move |x| (cz - 1..=cz + 1).map(move |z| (x, z)))
            .flat_map(|c| near.get(&c).into_iter().flatten().copied())
            .collect::<Vec<(Point, f64)>>()
    };
    let mut out = Vec::new();
    for fence in fences {
        if fence.kind.yard() {
            out.push(fence);
            continue;
        }
        let reach = |r: f64| r + thickness(fence.kind) / 2.0 + GAP;
        // (Along each segment every cell's width, so a long one finds what's by its middle.)
        let along = fence.points.windows(2).flat_map(|w| {
            let n = ((w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) / Cells::CELL).ceil() as usize;
            (0..=n.max(1)).map(move |k| {
                add(
                    w[0],
                    scale(
                        (w[1].0 - w[0].0, w[1].1 - w[0].1),
                        k as f64 / n.max(1) as f64,
                    ),
                )
            })
        });
        let mut here: Vec<(Point, f64)> = along
            .flat_map(&standing_near)
            .filter(|&(q, r)| {
                (fence.points.windows(2)).any(|w| to_segment(q, w[0], w[1]) < reach(r))
            })
            .collect();
        here.sort_by(|a, b| (a.0.0, a.0.1).partial_cmp(&(b.0.0, b.0.1)).unwrap());
        here.dedup_by(|a, b| a.0 == b.0);
        if fence.way != 0 || here.is_empty() {
            out.push(fence);
            continue;
        }
        // Along the fence in steps of a few centimetres, its runs clear of every pole.
        let clear =
            |p: Point| (here.iter()).all(|&(q, r)| (q.0 - p.0).hypot(q.1 - p.1) >= reach(r));
        let mut run: Vec<Point> = Vec::new();
        let mut runs: Vec<Vec<Point>> = Vec::new();
        for (k, w) in fence.points.windows(2).enumerate() {
            let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
            let steps = (len / 0.05).ceil().max(1.0) as usize;
            for i in usize::from(k > 0)..=steps {
                let t = i as f64 / steps as f64;
                let p = add(w[0], scale((w[1].0 - w[0].0, w[1].1 - w[0].1), t));
                let corner = i == 0 || i == steps;
                if !clear(p) {
                    if run.len() >= 2 {
                        runs.push(std::mem::take(&mut run));
                    }
                    run.clear();
                } else if corner
                    || run.is_empty()
                    || !clear(add(
                        p,
                        scale((w[1].0 - w[0].0, w[1].1 - w[0].1), 0.05 / len.max(1e-9)),
                    ))
                {
                    // (A run's points: the fence's own and where it meets a gap.)
                    run.push(p);
                }
            }
        }
        if run.len() >= 2 {
            runs.push(run);
        }
        for points in runs {
            out.push(Fence {
                way: 0,
                home: None,
                kind: fence.kind,
                height: fence.height,
                width: fence.width,
                points,
            });
        }
    }
    out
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

    /// Whether nothing of street `of` (kept as its room) stands within `reach` of `p` (at
    /// most three times `CELL`).
    fn none_within_of(&self, p: Point, reach: f64, of: usize) -> bool {
        let (cx, cz) = Self::cell(p);
        (cx - 3..=cx + 3).all(|x| {
            (cz - 3..=cz + 3).all(|z| {
                (self.0.get(&(x, z)).into_iter().flatten())
                    .all(|&(q, s)| s != of as f64 || (q.0 - p.0).hypot(q.1 - p.1) >= reach)
            })
        })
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

    /// A fence through a lantern's pole gets a gap round it, the rest of it stays.
    #[test]
    fn a_fence_gets_a_gap_round_a_lantern() {
        let fence = Fence {
            way: 0,
            home: None,
            kind: crate::fences::FenceKind::Metal,
            height: 1.2,
            width: 0.0,
            points: (0..=20).map(|i| (i as f64 * 0.5, 2.0)).collect(),
        };
        let pole = Lantern {
            at: (5.0, 2.0),
            angle: 0.0,
            wall: false,
        };
        let cut = cut_gaps(vec![fence], &poles(&[pole]));
        assert_eq!(cut.len(), 2);
        let reach = POLE + thickness(crate::fences::FenceKind::Metal) / 2.0 + GAP;
        for f in &cut {
            for &p in &f.points {
                assert!((p.0 - 5.0).abs() >= reach - 1e-6, "{p:?}");
            }
        }
        assert!((cut[0].points.last().unwrap().0 - (5.0 - reach)).abs() < 0.06);
        assert!((cut[1].points[0].0 - (5.0 + reach)).abs() < 0.06);
    }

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
                shop: false,
                id: 500 + k as u64,
                age: 0,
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
