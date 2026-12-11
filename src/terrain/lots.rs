//! Parking lots (see "Parking lots" in `src/editor/CLAUDE.md`): areas of their own
//! surface the bake levelled smooth. They lie on the terrain's own triangles (so the
//! physics drives on what's drawn), drawn in their surface's colour cut cleanly along
//! their outlines (`cut`); their land use is paved (`Terrain::land_class`), and what they
//! are drives as their kind (`Terrain::ground`). Traffic keeps out of them (`Terrain::
//! in_lot`, the network).

use super::*;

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
        let edge = (self.rings.iter().flat_map(|r| r.windows(2)))
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                a.lerp(b, t).distance(p)
            })
            .fold(f32::INFINITY, f32::min);
        if self.contains(p) { edge } else { -edge }
    }
}

/// Which lots reach into each chunk of the rectangle: (chunk, lot) pairs sorted by chunk.
/// Shared by a terrain's clones.
#[derive(Clone, Default)]
pub(super) struct LotGrid(std::sync::Arc<Vec<(u32, u32)>>);

impl LotGrid {
    pub(super) fn new(lots: &[Lot], layout: &Layout) -> Self {
        let mut pairs = Vec::new();
        for (k, lot) in lots.iter().enumerate() {
            let (a, b) = (layout.chunk_of(lot.lo), layout.chunk_of(lot.hi));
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

    /// The lots reaching into chunk `index` (by their place in `lots`).
    pub(super) fn lots_in_chunk(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.lot_grid.in_chunk(index)
    }
}
