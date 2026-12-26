//! What of the map is near a place: a grid of the roads' pieces and of the houses, for the
//! minimap, which draws a small part of the map every frame. Built with the map's layers, a little a
//! frame.

use std::time::Duration;

use bevy::platform::time::Instant;
use bevy::prelude::*;

use super::{Simplified, TOLERANCES};
use crate::terrain::{RoadKind, Terrain};

/// The grid's cells (m).
const CELL: f32 = 256.0;
/// The finest of the roads' levels (`TOLERANCES`) are in the grid: the coarser ones are for zooms
/// the minimap never has.
pub(super) const LEVELS: usize = 2;
const _: () = assert!(LEVELS <= TOLERANCES.len());
/// A road's piece has at most this many stretches between points, and ends once it's this long (m).
const PIECE: usize = 16;
const PIECE_LENGTH: f32 = CELL / 2.0;
/// Roads and houses put into the grid between looks at the clock.
const PER_LOOK: usize = 64;

/// Some of a road's points at one level: the road's place in `Near::order`, its first and last
/// point.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Piece {
    pub rank: u32,
    pub from: u32,
    pub to: u32,
}

pub(super) struct Near {
    /// The roads the maps draw, bottom to top: paths (not sidewalks), then the others by kind
    /// (`RoadKind::ALL`), each in the map's order.
    pub order: Vec<u32>,
    /// The houses the maps draw (`super::houses`).
    pub houses: Vec<[Vec2; 4]>,
    /// The first cell's corner, and how many cells there are each way.
    lo: Vec2,
    size: [usize; 2],
    /// Per level and cell the pieces reaching into it, per cell the houses doing so.
    pieces: [Vec<Vec<Piece>>; LEVELS],
    in_cells: Vec<Vec<u32>>,
    /// Roads (of `order`), then houses put in so far.
    done: usize,
}

impl Near {
    pub fn new(terrain: &Terrain) -> Self {
        let numbered = || terrain.roads.iter().zip(0u32..);
        let paths = numbered()
            .filter(|(road, _)| road.path && !road.raised)
            .map(|(_, r)| r);
        let others = RoadKind::ALL.into_iter().flat_map(|kind| {
            numbered()
                .filter(move |(road, _)| !road.path && road.kind == kind)
                .map(|(_, r)| r)
        });
        let (lo, hi) = terrain.bounds();
        let size = ((hi - lo) / CELL).ceil().max(Vec2::ONE);
        let size = [size.x as usize, size.y as usize];
        let cells = size[0] * size[1];
        Self {
            order: paths.chain(others).collect(),
            houses: super::houses(terrain),
            lo,
            size,
            pieces: std::array::from_fn(|_| vec![Vec::new(); cells]),
            in_cells: vec![Vec::new(); cells],
            done: 0,
        }
    }

    /// Puts roads (simplified: `roads`) and houses in for up to `budget`; whether all are.
    pub fn advance(&mut self, terrain: &Terrain, roads: &Simplified, budget: Duration) -> bool {
        let start = Instant::now();
        let all = self.order.len() + self.houses.len();
        while self.done < all {
            if self.done < self.order.len() {
                self.add_road(terrain, roads, self.done);
            } else {
                self.add_house(self.done - self.order.len());
            }
            self.done += 1;
            if self.done.is_multiple_of(PER_LOOK) && start.elapsed() >= budget {
                break;
            }
        }
        self.done == all
    }

    fn add_road(&mut self, terrain: &Terrain, roads: &Simplified, rank: usize) {
        let r = self.order[rank] as usize;
        let room = Vec2::splat(terrain.roads[r].width / 2.0);
        for level in 0..LEVELS {
            let points = roads.road(level, r);
            let mut from = 0;
            while from + 1 < points.len() {
                let (mut lo, mut hi) = (points[from], points[from]);
                let (mut to, mut length) = (from, 0.0);
                while to + 1 < points.len() && to - from < PIECE && length < PIECE_LENGTH {
                    to += 1;
                    length += points[to].distance(points[to - 1]);
                    (lo, hi) = (lo.min(points[to]), hi.max(points[to]));
                }
                let piece = Piece {
                    rank: rank as u32,
                    from: from as u32,
                    to: to as u32,
                };
                for cell in cells(self.lo, self.size, lo - room, hi + room) {
                    self.pieces[level][cell].push(piece);
                }
                from = to;
            }
        }
    }

    fn add_house(&mut self, i: usize) {
        let house = &self.houses[i];
        let (lo, hi) = house[1..]
            .iter()
            .fold((house[0], house[0]), |(lo, hi), &p| (lo.min(p), hi.max(p)));
        for cell in cells(self.lo, self.size, lo, hi) {
            self.in_cells[cell].push(i as u32);
        }
    }

    /// The roads' pieces at `level` that may reach into the box `lo`..`hi` (map points), into
    /// `found`: in the order they're drawn, those of a road that follow on each other as one.
    pub fn roads(&self, level: usize, (lo, hi): (Vec2, Vec2), found: &mut Vec<Piece>) {
        found.clear();
        for cell in cells(self.lo, self.size, lo, hi) {
            found.extend_from_slice(&self.pieces[level][cell]);
        }
        found.sort_unstable();
        found.dedup_by(|next, piece| {
            let on = next.rank == piece.rank && next.from <= piece.to;
            if on {
                piece.to = piece.to.max(next.to);
            }
            on
        });
    }

    /// The houses that may reach into the box `lo`..`hi` (map points), into `found`.
    pub fn houses(&self, (lo, hi): (Vec2, Vec2), found: &mut Vec<u32>) {
        found.clear();
        for cell in cells(self.lo, self.size, lo, hi) {
            found.extend_from_slice(&self.in_cells[cell]);
        }
        found.sort_unstable();
        found.dedup();
    }
}

/// The cells of a grid from `corner`, `size` cells each way, that the box `lo`..`hi` reaches into
/// (what's past the grid's edge counts as in the cells there).
fn cells(
    corner: Vec2,
    size: [usize; 2],
    lo: Vec2,
    hi: Vec2,
) -> impl Iterator<Item = usize> + use<> {
    let last = Vec2::new((size[0] - 1) as f32, (size[1] - 1) as f32);
    let cell = |p: Vec2| ((p - corner) / CELL).floor().clamp(Vec2::ZERO, last);
    let (a, b) = (cell(lo).as_uvec2(), cell(hi).as_uvec2());
    let across = size[0];
    (a.y..=b.y).flat_map(move |y| (a.x..=b.x).map(move |x| y as usize * across + x as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the boxes round two spans touch.
    fn touch(a: (Vec2, Vec2), b: (Vec2, Vec2)) -> bool {
        a.0.cmple(b.1).all() && b.0.cmple(a.1).all()
    }

    fn around(points: &[Vec2], room: f32) -> (Vec2, Vec2) {
        let lo = points.iter().copied().reduce(Vec2::min).unwrap();
        let hi = points.iter().copied().reduce(Vec2::max).unwrap();
        (lo - room, hi + room)
    }

    /// The grid finds the same stretches of road, in the same order, and the same houses in a
    /// box as looking through all of the map: in villages, at the motorway, at the map's edge.
    #[test]
    fn the_grid_finds_what_the_full_search_does() {
        let terrain = Terrain::baked();
        let mut simplified = Simplified::new();
        assert!(simplified.advance(&terrain.roads, Duration::MAX));
        let mut near = Near::new(&terrain);
        assert!(near.advance(&terrain, &simplified, Duration::MAX));
        let (lo, hi) = terrain.bounds();
        let places = [
            (Vec2::new(-2650.0, -1780.0), 150.0),
            (Vec2::new(645.0, 2572.0), 250.0),
            (Vec2::new(4695.0, 1486.0), 900.0),
            ((lo + hi) / 2.0, 1300.0),
            (lo, 800.0),
            (hi + 50.0, 700.0),
        ];
        let (mut pieces, mut houses) = (Vec::new(), Vec::new());
        let mut most = 0;
        for (at, reach) in places {
            let wanted = (at - reach, at + reach);
            for level in 0..LEVELS {
                near.roads(level, wanted, &mut pieces);
                let stretch = |rank: usize, k: usize| {
                    let r = near.order[rank] as usize;
                    let points = &simplified.road(level, r)[k..k + 2];
                    let room = terrain.roads[r].width / 2.0;
                    touch(around(points, room), wanted).then_some((rank, k))
                };
                let found: Vec<_> = (pieces.iter())
                    .flat_map(|piece| {
                        (piece.from..piece.to)
                            .filter_map(|k| stretch(piece.rank as usize, k as usize))
                    })
                    .collect();
                let full: Vec<_> = (0..near.order.len())
                    .flat_map(|rank| {
                        let r = near.order[rank] as usize;
                        (0..simplified.road(level, r).len().saturating_sub(1))
                            .filter_map(move |k| stretch(rank, k))
                    })
                    .collect();
                assert!(found == full, "level {level} at {at}");
                most = most.max(full.len());
            }
            near.houses(wanted, &mut houses);
            let inside = |i: &u32| touch(around(&near.houses[*i as usize], 0.0), wanted);
            let found: Vec<u32> = houses.iter().copied().filter(inside).collect();
            let full: Vec<u32> = (0..near.houses.len() as u32).filter(inside).collect();
            assert!(found == full, "houses at {at}");
        }
        assert!(most > 1000, "{most} stretches at the busiest place");
    }
}
