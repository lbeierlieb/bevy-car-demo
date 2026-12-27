//! Parking lots (see "Parking lots" in `src/editor/CLAUDE.md`): areas of their own
//! surface the bake levelled smooth. They lie on the terrain's own triangles (so the
//! physics drives on what's drawn), drawn in their surface's colour cut cleanly along
//! their outlines (`cut`); their land use is paved (`Terrain::land_class`), and what they
//! are drives as their kind (`Terrain::ground`). Traffic keeps out of them (`Terrain::
//! in_lot`, the network). Where cars may be put on one: `Terrain::lot_spots`.

use super::*;
use crate::maths;

/// Spots for cars on a lot (`Terrain::lot_spots`): this far apart along the lot (rows, m)
/// and across it (side by side, m), each car's middle this far inside the lot at least,
/// and this far clear of any obstacle (m).
pub const LOT_ROWS: f32 = 8.0;
pub const LOT_COLUMNS: f32 = 4.5;
pub const LOT_IN: f32 = 4.0;
pub const LOT_CLEAR: f32 = 3.5;

/// A parking lot: its surface and its outline.
#[derive(Clone)]
pub struct Lot {
    pub kind: RoadKind,
    /// Closed rings (the first point again at the end), outer and inner alike: inside is
    /// where a ray crosses them an odd number of times.
    pub rings: Vec<Vec<Vec2>>,
    lo: Vec2,
    hi: Vec2,
}

impl Lot {
    pub(super) fn new(kind: RoadKind, rings: Vec<Vec<Vec2>>) -> Self {
        let (lo, hi) = (rings.iter().flatten()).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        });
        Self {
            kind,
            rings,
            lo,
            hi,
        }
    }

    /// Its bounding box's lower and upper corners.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        (self.lo, self.hi)
    }

    /// Whether `p` is inside.
    pub fn contains(&self, p: Vec2) -> bool {
        if p.cmplt(self.lo).any() || p.cmpgt(self.hi).any() {
            return false;
        }
        let mut inside = false;
        for w in self.rings.iter().flat_map(|r| r.windows(2)) {
            let (a, b) = (w[0], w[1]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
        inside
    }

    /// How far inside `p` is (m from the outline; negative outside).
    pub fn depth(&self, p: Vec2) -> f32 {
        let edge = self.closest(p).distance(p);
        if self.contains(p) { edge } else { -edge }
    }

    /// The point on the outline nearest `p`.
    pub fn closest(&self, p: Vec2) -> Vec2 {
        (self.rings.iter().flat_map(|r| r.windows(2)))
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                a.lerp(b, t)
            })
            .min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
            .unwrap_or(p)
    }
}

/// Which lots reach into each chunk of the rectangle: (chunk, lot) pairs sorted by chunk.
/// Shared by a terrain's clones.
#[derive(Clone, Default)]
pub(super) struct LotGrid(std::sync::Arc<Vec<(u32, u32)>>);

impl LotGrid {
    pub(super) fn new(lots: &[Lot], layout: &Layout) -> Self {
        Self::of_bounds(lots.iter().map(Lot::bounds), layout)
    }

    /// The same for anything with these bounds (lower and upper corners), by its place.
    pub(super) fn of_bounds(bounds: impl Iterator<Item = (Vec2, Vec2)>, layout: &Layout) -> Self {
        let mut pairs = Vec::new();
        for (k, (lo, hi)) in bounds.enumerate() {
            let (a, b) = (layout.chunk_of(lo), layout.chunk_of(hi));
            for cz in a.y.max(0)..=b.y.min(layout.chunks_z as i32 - 1) {
                for cx in a.x.max(0)..=b.x.min(layout.chunks_x as i32 - 1) {
                    pairs.push((
                        (cz as usize * layout.chunks_x + cx as usize) as u32,
                        k as u32,
                    ));
                }
            }
        }
        pairs.sort_unstable();
        Self(std::sync::Arc::new(pairs))
    }

    /// The lots reaching into chunk `index`.
    pub(super) fn in_chunk(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let index = index as u32;
        let start = self.0.partition_point(|&(c, _)| c < index);
        (self.0[start..].iter())
            .take_while(move |&&(c, _)| c == index)
            .map(|&(_, k)| k as usize)
    }
}

/// Tells the roads which of their segments are in a lot (`Road::in_lots`): an aisle, a
/// street or a footpath over a lot is the lot's surface there, so the lot is all of one
/// look. Not bridges, waterways, rails or what a kerb raises. So with the corners filled
/// between them.
pub(super) fn lay_roads(roads: &mut [Road], corners: &mut [Corner], lots: &[Lot]) {
    for corner in corners {
        // (The middle of its arc: the node it spans from is under the roads.)
        let middle = corner.points[corner.points.len() / 2].xz();
        if let Some(lot) = lots.iter().find(|lot| lot.contains(middle)) {
            corner.kind = lot.kind;
        }
    }
    let mut found: Vec<(usize, usize, RoadKind)> = Vec::new();
    for (r, road) in roads.iter().enumerate() {
        if road.bridge || road.raised || road.rail() || road.kind == RoadKind::Water {
            continue;
        }
        let (lo, hi) = (road.points.iter()).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        });
        for lot in lots {
            let (a, b) = lot.bounds();
            if a.cmpgt(hi).any() || b.cmplt(lo).any() {
                continue;
            }
            for (i, w) in road.points.windows(2).enumerate() {
                if lot.contains((w[0] + w[1]) / 2.0) {
                    found.push((r, i, lot.kind));
                }
            }
        }
    }
    found.sort_by_key(|&(r, i, _)| (r, i));
    found.dedup_by_key(|&mut (r, i, _)| (r, i));
    for (r, i, kind) in found {
        let runs = &mut roads[r].in_lots;
        match runs.last_mut() {
            Some((first, count, k)) if *k == kind && *first + *count == i as u32 => *count += 1,
            _ => runs.push((i as u32, 1, kind)),
        }
    }
}

impl Terrain {
    /// The parking lot `p` is in, if any.
    pub fn lot_at(&self, p: Vec2) -> Option<&Lot> {
        if self.lots.is_empty() {
            return None;
        }
        (self.lot_grid.in_chunk(self.chunk_at(p)))
            .map(|k| &self.lots[k])
            .find(|lot| lot.contains(p))
    }

    /// Whether `p` is in a parking lot at least `margin` in from its outline.
    pub fn in_lot(&self, p: Vec2, margin: f32) -> bool {
        self.lot_at(p).is_some_and(|lot| lot.depth(p) >= margin)
    }

    /// Spots for cars on `lot`, nearest `at` first: side by side in rows along its longest
    /// side, lined up on `at` (on the outline's point nearest it if it's outside), all
    /// facing the lot's end nearer a road for cars (the way out); each `LOT_IN` inside the
    /// lot, `LOT_CLEAR` clear of every obstacle (a lamp post, a tree, a parked car), where
    /// a car may be set down, and where `keep` says. As (position in xz, yaw). No bays:
    /// lots have none (see "Parking lots" in `src/editor/CLAUDE.md`).
    pub fn lot_spots(&self, lot: &Lot, at: Vec2, keep: impl Fn(Vec2) -> bool) -> Vec<(Vec2, f32)> {
        // Along the longest side, towards the end nearer the road.
        let Some(along) = (lot.rings.iter().flat_map(|ring| ring.windows(2)))
            .map(|w| w[1] - w[0])
            .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .and_then(|side| side.try_normalize())
        else {
            return Vec::new();
        };
        let (lo, hi) = lot.bounds();
        let middle = (lo + hi) / 2.0;
        let along = match self.paved_road_near(middle) {
            Some((road, ..)) if (road - middle).dot(along) < 0.0 => -along,
            _ => along,
        };
        let across = along.perp();
        let from = if lot.contains(at) {
            at
        } else {
            lot.closest(at)
        };
        // (Far enough each way from `from` to cover the lot.)
        let reach = (hi - lo).length() / 2.0 + from.distance(middle);
        let clear = |p: Vec2| {
            (self.obstacles.near(p, LOT_CLEAR + 1.0)).all(|b| {
                // (`p` in the box's own frame.)
                let local = Vec2::from_angle(-b.angle).rotate(p - b.center);
                let outside = (local.abs() - b.half).max(Vec2::ZERO);
                outside.length() >= LOT_CLEAR
            })
        };
        let rows = (reach / LOT_ROWS).ceil() as i32;
        let columns = (reach / LOT_COLUMNS).ceil() as i32;
        let mut spots = Vec::new();
        for row in -rows..=rows {
            for column in -columns..=columns {
                let p = from + along * row as f32 * LOT_ROWS + across * column as f32 * LOT_COLUMNS;
                if lot.depth(p) >= LOT_IN && self.set_down_inside(p) && clear(p) && keep(p) {
                    spots.push(p);
                }
            }
        }
        spots.sort_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
        let yaw = maths::atan2(-along.x, -along.y);
        spots.into_iter().map(|p| (p, yaw)).collect()
    }

    /// The lots reaching into chunk `index` (by their place in `lots`).
    pub(super) fn lots_in_chunk(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.lot_grid.in_chunk(index)
    }
}
