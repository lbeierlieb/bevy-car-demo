//! What grows on a chunk's ground (the graphics setting "Foliage"): a point every half metre
//! (the villages' cells' corners, `format::village`) with the drawn ground's height and what
//! `shaders/foliage.wesl` needs to place low plants there and colour them as the ground
//! (`Terrain::growth`), a word a point, made with the chunk from its ground mesh as drawn.
//!
//! - A point is bare (`GROWTH` 0) unless every triangle of the ground that meets it is land
//!   (`detail::PLAIN` isn't; roads and lots aren't in the mesh at all), of a use things grow on,
//!   not too steep, no paved, gravel or soil cell of the villages' layer touches it, and no
//!   house, no large thing and no low bridge stands there. A plant grows only where all four
//!   points round it do (the shader's rule, `Growth::at` its twin), so none is ever on what's
//!   bare.
//! - Otherwise `GROWTH` is how far the nearest bare point of the chunk is (`APART` a step): lower
//!   plants near an edge. Beside a road the verge says so across chunks too.
//! - Nothing grows in the water as drawn (`WaterMesh`); points beside it are `REEDS`.

use super::detail::{GREEN_TIMES, PLAIN, VERGE};
use super::format::class::*;
use super::format::village::{self, SUB};
use super::village::Border;
use super::*;

/// What a point's four bits of kind are besides the land's classes (`format::class`): a lawn of
/// the villages' layer, a water's edge.
pub(crate) const VILLAGE_LAWN: u8 = 14;
pub(crate) const REEDS: u8 = 15;
/// The kind of a point without ground (under a road, a lot): its height says nothing. The class
/// of what's paved, where nothing grows either.
pub(crate) const NO_GROUND: u8 = PAVED;
/// How far from what's bare a step of `GROWTH` is (m).
pub(crate) const APART: f32 = 0.25;
/// The most the photo's tint is told as (stops, greenness: `mesh::tint`'s bounds).
pub(crate) const LIGHT: f32 = 0.3;
pub(crate) const GREEN: f32 = 0.05;
/// Ground whose normal's y is below this shows bare earth (`ground.wesl`).
const BARE: f32 = 0.86;
/// How far from the water's edge reeds grow (m).
const BY_WATER: f32 = 0.8;
/// How far round a house nothing grows (m).
const ROUND_HOUSES: f32 = 0.2;
/// A bridge's deck this low over the ground (m) leaves no room.
const LOW_BRIDGE: f32 = 1.2;
/// The words before the points: the heights' lowest and their step (m, as floats).
pub(crate) const HEAD: usize = 2;

/// What's found at a point.
#[derive(Clone, Copy)]
struct Point {
    height: f32,
    /// Met by a triangle of the ground; one of them bare.
    met: bool,
    bare: bool,
    kind: u8,
    /// How far from a road (m, at most `VERGE`).
    away: f32,
    tint: Vec2,
    /// In the water.
    wet: bool,
}

/// Whether plants grow on a land use class.
pub(crate) fn grows(class: u8) -> bool {
    !matches!(
        class,
        FARMLAND | STUBBLE | PLOUGHED | GREEN_CROP | WATER | PAVED | YARD
    )
}

impl Terrain {
    /// How many points a chunk has along a side.
    pub fn growth_side(&self) -> usize {
        self.chunk_cells * SUB + 1
    }

    /// Chunk `index`'s words: `HEAD`, then its points in rows (low 16 bits the height, then 4 the
    /// kind, 3 each the growth, the verge, the tint's light and its green), from its ground as
    /// drawn in detail (`mesh`, `uvs`: `detail_ground`) and its water; `round` the outlines near it that
    /// nothing grows in. None where nothing grows at all.
    pub fn growth(
        &self,
        index: usize,
        mesh: &FlatMesh,
        uvs: &[[i16; 2]],
        water: &WaterMesh,
        round: &mut dyn Iterator<Item = Vec<Vec2>>,
    ) -> Option<Vec<u32>> {
        let _span = crate::profile_span!("chunk foliage's ground");
        let side = self.growth_side();
        let step = self.cell / SUB as f32;
        let (lo, _) = self.chunk_bounds(index);
        let mut points = vec![
            Point {
                height: 0.0,
                met: false,
                bare: false,
                kind: 0,
                away: VERGE,
                tint: Vec2::ZERO,
                wet: false,
            };
            side * side
        ];
        for (t, &uv) in uvs.iter().step_by(3).enumerate() {
            let v = [0, 1, 2].map(|k| Vec3::from_array(mesh.positions[3 * t + k]));
            let flat = v.map(|v| (v.xz() - lo) / step);
            let land = (uv != PLAIN).then(|| Land::of(uv, (flat[0] + flat[1] + flat[2]) / 3.0));
            let color = [0, 1, 2].map(|k| Vec4::from_array(mesh.colors[3 * t + k]));
            let up = [0, 1, 2].map(|k| mesh.normals[3 * t + k][1]);
            let bank = (color[0].w * 255.0).round() as u32 >> 7 != 0;
            // (A corner of what's bare may lie between the points. The map's edge has a wall.)
            let lies = (flat[1] - flat[0]).perp_dot(flat[2] - flat[0]).abs() > 1e-9;
            if land.is_none() && lies {
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let steps = (2.0 * flat[a].distance(flat[b])).ceil().max(1.0);
                    for n in 0..steps as u32 {
                        let p = flat[a].lerp(flat[b], n as f32 / steps).floor();
                        for (x, z) in within(side, p, p + 1.0) {
                            points[z * side + x].bare = true;
                        }
                    }
                }
            }
            covered(side, flat, |x, z, w| {
                let p = Vec2::new(x as f32, z as f32);
                let point = &mut points[z * side + x];
                point.met = true;
                point.height = w.dot(Vec3::new(v[0].y, v[1].y, v[2].y));
                let Some(land) = &land else {
                    point.bare = true;
                    return;
                };
                let c = color[0] * w.x + color[1] * w.y + color[2] * w.z;
                point.kind = land.kind(p);
                point.bare |= !grows(point.kind) || (!bank && w.dot(Vec3::from(up)) < BARE);
                point.away = VERGE * (1.0 - (2.0 * c.z - 1.0).max(0.0));
                point.tint = Vec2::new(c.x - 0.5, (c.y - 0.5) / GREEN_TIMES);
            });
        }
        for tri in water.wets() {
            let flat = tri.map(|(p, _)| (p - lo) / step);
            let inside = Vec3::from(tri.map(|(_, inside)| inside));
            covered(side, flat, |x, z, w| {
                points[z * side + x].wet |= w.dot(inside) > 0.0
            });
        }
        self.villages_growth(index, side, &mut points);
        for outline in round {
            let outline: Vec<Vec2> = outline.iter().map(|p| (p - lo) / step).collect();
            inside(side, &outline, |k| points[k].bare = true);
        }
        self.under_roads(index, side, &mut points);
        points
            .iter()
            .any(|p| p.met && !p.bare)
            .then(|| words(&points, side, step))
    }

    /// The villages' layer over the points: paved, gravel and soil are bare, and lawn is lawn.
    fn villages_growth(&self, index: usize, side: usize, points: &mut [Point]) {
        let Some(chunk) = (self.chunk_here(index)).filter(|c| !c.village.is_empty()) else {
            return;
        };
        let cells = side - 1;
        let mut lay = |cell: usize, class: u8| {
            let at = cell / cells * side + cell % cells;
            for k in [at, at + 1, at + side, at + side + 1] {
                match class {
                    village::NONE => {}
                    village::LAWN => points[k].kind = VILLAGE_LAWN,
                    _ => points[k].bare = true,
                }
            }
        };
        for (k, b) in chunk.village.iter().enumerate() {
            lay(2 * k, b & 15);
            lay(2 * k + 1, b >> 4);
        }
        for &Border { cell, other, .. } in &chunk.borders {
            lay(usize::from(cell), other);
        }
    }

    /// Nothing grows through a road or a low bridge's deck: the ground runs on under them in
    /// places (bridges, their ends, junctions).
    fn under_roads(&self, index: usize, side: usize, points: &mut [Point]) {
        let (lo, hi) = self.chunk_bounds(index);
        let step = self.cell / SUB as f32;
        for (r, i) in self.road_grid.in_box(lo, hi) {
            let (r, i) = (r as usize, i as usize);
            let Some(road) = self.roads.get(r) else {
                if let Some(corner) = self.corners.get(r - self.roads.len()) {
                    let outline = corner.points.iter().map(|p| (p.xz() - lo) / step);
                    inside(side, &outline.collect::<Vec<_>>(), |k| {
                        points[k].bare = true
                    });
                }
                continue;
            };
            if road.kind == RoadKind::Water {
                continue;
            }
            let room = if road.bridge { 0.5 } else { 0.0 };
            let reach = road.half_width_most() + room;
            let (a, b) = (road.points[i], road.points[i + 1]);
            let (from, to) = (a.min(b) - reach - lo, a.max(b) + reach - lo);
            for (x, z) in within(side, from / step, to / step) {
                let p = lo + Vec2::new(x as f32, z as f32) * step;
                let (on, along) = road.nearest_on(i, p);
                if on.distance(p) >= road.width_at(along) / 2.0 + room {
                    continue;
                }
                let t = (along - road.along[i]) / (road.along[i + 1] - road.along[i]).max(1e-6);
                let deck = road.heights[i] + (road.heights[i + 1] - road.heights[i]) * t;
                let point = &mut points[z * side + x];
                point.bare |= deck - point.height < LOW_BRIDGE;
            }
        }
    }

    /// The outlines of `buildings`' walls, with the room round them nothing grows in.
    pub fn grown_round<'a>(
        &'a self,
        buildings: impl Iterator<Item = usize> + 'a,
    ) -> impl Iterator<Item = Vec<Vec2>> + 'a {
        buildings.map(|k| {
            let outline = &self.buildings[k].outline;
            let middle = outline.iter().sum::<Vec2>() / outline.len().max(1) as f32;
            (outline.iter())
                .map(|&p| p + (p - middle).normalize_or_zero() * ROUND_HOUSES)
                .collect()
        })
    }
}

/// A triangle's land (`detail::Cell::uv`, unpacked).
struct Land {
    kinds: [u8; 4],
    /// Its cell's corner and side (in points).
    corner: Vec2,
    size: f32,
}

impl Land {
    /// Of a triangle whose middle is at `centre` (in points from the chunk's corner).
    fn of(uv: [i16; 2], centre: Vec2) -> Self {
        let [kinds, about] = uv.map(|n| (i32::from(n) + 32767) as u32);
        let size = (SUB << (about & 3)) as f32;
        Self {
            kinds: [0, 4, 8, 12].map(|by| (kinds >> by & 15) as u8),
            corner: (centre / size).floor() * size,
            size,
        }
    }

    /// The class at `p`: its nearest corner's (between two, either's).
    fn kind(&self, p: Vec2) -> u8 {
        let t = ((p - self.corner) / self.size).clamp(Vec2::ZERO, Vec2::ONE);
        let roll = hash(p.x as u32 * 73 + p.y as u32 * 9151);
        let far = |t: f32, roll: f32| usize::from(t > 0.5 || (t == 0.5 && roll < 0.5));
        self.kinds[2 * far(t.y, roll) + far(t.x, (roll * 57.0).fract())]
    }
}

/// The points in a box (in points from the chunk's corner).
fn within(side: usize, a: Vec2, b: Vec2) -> impl Iterator<Item = (usize, usize)> {
    let most = side as f32 - 1.0;
    let from = (a - 1e-3).ceil().clamp(Vec2::ZERO, Vec2::splat(most + 1.0));
    let to = (b + 1e-3)
        .floor()
        .clamp(Vec2::splat(-1.0), Vec2::splat(most));
    let (x0, x1) = (from.x as i32, to.x as i32);
    (from.y as i32..=to.y as i32)
        .flat_map(move |z| (x0..=x1).map(move |x| (x as usize, z as usize)))
}

/// Does `each` for the points in a triangle (in points from the chunk's corner), with its
/// corners' shares there.
fn covered(side: usize, tri: [Vec2; 3], mut each: impl FnMut(usize, usize, Vec3)) {
    let (ab, ac) = (tri[1] - tri[0], tri[2] - tri[0]);
    let det = ab.perp_dot(ac);
    if det.abs() < 1e-9 {
        return;
    }
    let (a, b) = bounds(&tri);
    for (x, z) in within(side, a, b) {
        let ap = Vec2::new(x as f32, z as f32) - tri[0];
        let (s, r) = (ap.perp_dot(ac) / det, ab.perp_dot(ap) / det);
        let shares = Vec3::new(1.0 - s - r, s, r);
        if shares.min_element() >= -1e-3 {
            each(x, z, shares);
        }
    }
}

/// Does `each` for the points (their places in the rows) inside an outline (in points from
/// the chunk's corner).
fn inside(side: usize, outline: &[Vec2], mut each: impl FnMut(usize)) {
    let (a, b) = bounds(outline);
    for (x, z) in within(side, a, b) {
        let p = Vec2::new(x as f32, z as f32);
        let ends = outline.iter().zip(outline.iter().cycle().skip(1));
        let crossed = ends.filter(|(a, b)| {
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
        });
        if crossed.count() % 2 == 1 {
            each(z * side + x);
        }
    }
}

/// How far each point is from the nearest `of` (m), going from point to point.
fn distances(side: usize, step: f32, of: impl Fn(usize) -> bool) -> Vec<f32> {
    let mut far: Vec<f32> = (0..side * side)
        .map(|k| if of(k) { 0.0 } else { f32::INFINITY })
        .collect();
    let across = step * std::f32::consts::SQRT_2;
    let mut pass = |back: bool| {
        for n in 0..side * side {
            let k = if back { side * side - 1 - n } else { n };
            let (x, z) = (k % side, k / side);
            // (Those already gone through in this pass.)
            let (first, last) = if back { (side - 1, 0) } else { (0, side - 1) };
            let (left, right) = (x != first, x != last);
            let other = |by: usize| if back { k + by } else { k - by };
            let mut best = far[k];
            if left {
                best = best.min(far[other(1)] + step);
            }
            if z != first {
                best = best.min(far[other(side)] + step);
                if left {
                    best = best.min(far[other(side + 1)] + across);
                }
                if right {
                    best = best.min(far[other(side - 1)] + across);
                }
            }
            far[k] = best;
        }
    };
    pass(false);
    pass(true);
    far
}

/// The points as `Terrain::growth` packs them.
fn words(points: &[Point], side: usize, step: f32) -> Vec<u32> {
    let bare = distances(side, step, |k| {
        let p = &points[k];
        !p.met || (p.bare && !p.wet)
    });
    let water = distances(side, step, |k| points[k].wet);
    let met = points.iter().filter(|p| p.met).map(|p| p.height);
    let (low, high) = met.fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(h), b.max(h)));
    let scale = ((high - low) / 65535.0).max(1e-4);
    let part = |v: f32, most: f32| ((v.clamp(0.0, 1.0) * most).round()) as u32;
    let mut words = Vec::with_capacity(HEAD + points.len());
    words.extend([low.to_bits(), scale.to_bits()]);
    words.extend(points.iter().enumerate().map(|(k, p)| {
        if !p.met {
            return u32::from(NO_GROUND) << 16;
        }
        let height = ((p.height - low) / scale).round() as u32;
        let growth = if p.bare || p.wet {
            0
        } else {
            ((bare[k] / APART).round() as u32).clamp(1, 7)
        };
        let kind = if water[k] <= BY_WATER { REEDS } else { p.kind };
        let tint = (p.tint / Vec2::new(LIGHT, GREEN) + 1.0) / 2.0;
        height
            | u32::from(kind) << 16
            | growth << 20
            | part(p.away / VERGE, 7.0) << 23
            | part(tint.x, 6.0) << 26
            | part(tint.y, 6.0) << 29
    }));
    words
}

/// What grows at `local` (in points from the chunk's corner) by a chunk's `words`, as the shader
/// finds it (`spot`): the ground's height (m), how far what's bare is (m) and the kinds of the
/// four points round it; none where nothing does.
#[cfg(test)]
pub(crate) fn at(words: &[u32], side: usize, local: Vec2) -> Option<(f32, f32, [u8; 4])> {
    let i = local
        .floor()
        .clamp(Vec2::ZERO, Vec2::splat(side as f32 - 2.0));
    let t = (local - i).clamp(Vec2::ZERO, Vec2::ONE);
    let first = HEAD + i.y as usize * side + i.x as usize;
    let four = [first, first + 1, first + side, first + side + 1].map(|k| words[k]);
    let growth = four.map(|w| w >> 20 & 7);
    if growth.contains(&0) {
        return None;
    }
    let mix = |v: [f32; 4]| {
        (v[0] * (1.0 - t.x) + v[1] * t.x) * (1.0 - t.y) + (v[2] * (1.0 - t.x) + v[3] * t.x) * t.y
    };
    let (low, scale) = (f32::from_bits(words[0]), f32::from_bits(words[1]));
    Some((
        low + scale * mix(four.map(|w| (w & 0xffff) as f32)),
        APART * mix(growth.map(|g| g as f32)),
        four.map(|w| (w >> 16 & 15) as u8),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The distances go round corners, over the whole square.
    #[test]
    fn distances_are_to_the_nearest() {
        let side = 9;
        let far = distances(side, 0.5, |k| k == 4 * side + 4 || k == 0);
        for (k, far) in far.iter().enumerate() {
            let p = Vec2::new((k % side) as f32, (k / side) as f32) * 0.5;
            let true_one = p.length().min(p.distance(Vec2::splat(2.0)));
            assert!(*far >= true_one - 1e-4 && *far < 1.09 * true_one + 1e-4);
        }
        assert!(distances(3, 0.5, |_| false).iter().all(|d| d.is_infinite()));
    }
}
