//! Edgings: the lines of kerbstones and setts along the street space's edges
//! (`format::edging`, the bake's `yards.rs`), only seen: flush with the ground, painted on
//! it with the road markings' mesh (no draw call of their own). They're laid on the ground's
//! drawn triangles, which beside a road aren't the grid's (`cut`).

use bevy::math::{Vec2, Vec3, Vec3Swizzles};

use super::format::edging::{COUNT, KERBSTONE, WIDTH};
use super::patches::{counter_clockwise, lay};
use super::{FlatMesh, Terrain};

/// Over the ground (m): under the roads' markings.
const LIFT: f32 = 0.006;
/// Long lines are laid in pieces of this at most (m), so a piece never spans much uneven
/// ground.
const PIECE: f32 = 6.0;
/// The ground's triangles are looked up by squares this wide (m).
const SQUARE: f32 = 4.0;
/// Granite kerbstones, light; setts, darker (linear, as the ground's classes).
const STONE: [f32; 4] = [0.30, 0.29, 0.275, 1.0];
const SETT: [f32; 4] = [0.125, 0.12, 0.115, 1.0];

/// An edging of a chunk: its kind (`format::edging`) and middle line.
#[derive(Clone, Debug, PartialEq)]
pub struct Edging {
    pub kind: u8,
    pub points: Vec<Vec2>,
}

impl Edging {
    /// An edging as read, if it's one.
    pub(super) fn checked(kind: u8, points: Vec<Vec2>) -> Result<Self, String> {
        if kind >= COUNT {
            return Err(format!("no edging is of kind {kind}"));
        }
        if points.len() < 2 {
            return Err(format!("an edging of {} points", points.len()));
        }
        Ok(Self { kind, points })
    }

    /// The line's points either side, the corners mitred.
    fn sides(&self) -> Vec<[Vec2; 2]> {
        let half = WIDTH[usize::from(self.kind)] as f32 / 2.0;
        let p = &self.points;
        let way = |k: usize| (p[k + 1] - p[k]).normalize_or_zero();
        (0..p.len())
            .map(|k| {
                let (a, b) = (way(k.saturating_sub(1)), way(k.min(p.len() - 2)));
                let across = (a + b).normalize_or(b).perp();
                // (A sharp corner's mitre isn't drawn out.)
                let reach = half / across.dot(b.perp()).max(0.5);
                [p[k] - across * reach, p[k] + across * reach]
            })
            .collect()
    }
}

impl Terrain {
    /// Whether chunk `index` has edgings: the parcel map is traced there, and the villages'
    /// ground drawn with straighter borders (`shaders/ground.wesl`).
    pub fn has_edgings(&self, index: usize) -> bool {
        self.chunk(index).is_some_and(|c| !c.edgings.is_empty())
    }
}

/// Lays chunk `index`'s edgings on its ground's triangles as drawn (`ground`).
pub fn paint(terrain: &Terrain, index: usize, ground: &FlatMesh, mesh: &mut FlatMesh) {
    let Some(chunk) = terrain.chunk(index).filter(|c| !c.edgings.is_empty()) else {
        return;
    };
    // The triangles by the squares they reach into.
    let (lo, hi) = terrain.chunk_bounds(index);
    let side = ((hi.x - lo.x) / SQUARE).ceil() as usize;
    let squares = |a: Vec2, b: Vec2| {
        let at = |v: f32| ((v / SQUARE).max(0.0) as usize).min(side - 1);
        let (a, b) = (a - lo, b - lo);
        (at(a.y)..=at(b.y)).flat_map(move |z| (at(a.x)..=at(b.x)).map(move |x| z * side + x))
    };
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); side * side];
    let triangles = ground.positions.as_chunks::<3>().0;
    let corners = |k: u32| triangles[k as usize].map(Vec3::from_array);
    for k in 0..triangles.len() as u32 {
        let [a, b, c] = corners(k).map(|p| p.xz());
        for s in squares(a.min(b).min(c), a.max(b).max(c)) {
            near[s].push(k);
        }
    }
    for edging in &chunk.edgings {
        let color = if edging.kind == KERBSTONE {
            STONE
        } else {
            SETT
        };
        for (ends, line) in edging.sides().windows(2).zip(edging.points.windows(2)) {
            let pieces = (line[0].distance(line[1]) / PIECE).ceil().max(1.0) as usize;
            for k in 0..pieces {
                let (s, t) = (k as f32 / pieces as f32, (k + 1) as f32 / pieces as f32);
                let at = |side: usize, t: f32| ends[0][side].lerp(ends[1][side], t);
                let quad = counter_clockwise(&[at(0, s), at(0, t), at(1, t), at(1, s)]);
                let from = quad.iter().copied().reduce(Vec2::min).unwrap();
                let to = quad.iter().copied().reduce(Vec2::max).unwrap();
                let mut under: Vec<u32> = squares(from, to)
                    .flat_map(|s| near[s].iter().copied())
                    .collect();
                under.sort_unstable();
                under.dedup();
                for k in under {
                    lay(&quad, corners(k), LIFT, color, mesh);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An edging is as wide as its kind says along its length and round its corners.
    #[test]
    fn an_edging_keeps_its_width_round_a_corner() {
        let edging = Edging::checked(
            KERBSTONE,
            vec![Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)],
        )
        .unwrap();
        let half = WIDTH[usize::from(KERBSTONE)] as f32 / 2.0;
        let sides = edging.sides();
        assert!((sides[0][0].distance(sides[0][1]) - 2.0 * half).abs() < 1e-5);
        for p in sides[1] {
            assert!(((p.x - 10.0).abs() - half).abs() < 1e-5, "{p}");
            assert!((p.y.abs() - half).abs() < 1e-5, "{p}");
        }
        assert!(Edging::checked(COUNT, vec![Vec2::ZERO; 2]).is_err());
        assert!(Edging::checked(KERBSTONE, vec![Vec2::ZERO]).is_err());
    }
}
