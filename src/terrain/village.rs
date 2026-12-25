//! The villages' ground at half a metre (the bake's `surfaces.rs`, `format::village`):
//! per full-detail chunk with village land a layer of classes (asphalt, pavers, gravel,
//! lawn, soil) from the aerial photo, kept packed as the file has it (two cells a byte),
//! shared by the map's clones with its chunk. The wheels drive on it
//! (`Terrain::ground`: off the roads, lots, drives and patches, before the cell's land
//! use); near the eye it's drawn as it is (`scenery::ground`), farther each 2 m cell in its
//! most common paved, gravel or soil class (`Chunk::cell_color`).
//!
//! A lookup is the grid's coordinates `locate` gives (f32, the same bits everywhere)
//! made whole: no float sums of its own, so the server, the game and the web agree.

use super::*;
use format::village::{self, NONE, SUB};

/// The line a border between two classes takes through a cell of a layer (`village::RIM`),
/// only drawn: the wheels go by the cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Border {
    /// The cell in its chunk's layer.
    pub cell: u16,
    /// The class beyond the line.
    pub other: u8,
    pub from: u8,
    pub to: u8,
}

impl Border {
    pub const BYTES: usize = village::BORDER;

    pub fn bytes(self) -> [u8; Self::BYTES] {
        let [a, b] = self.cell.to_le_bytes();
        [a, b, self.other, self.from, self.to]
    }

    /// The borders of a layer of `cells` cells as read (`village::unpacked`).
    pub fn checked(borders: &[[u8; Self::BYTES]], cells: usize) -> Result<Vec<Self>, String> {
        (borders.iter())
            .map(|&[a, b, other, from, to]| {
                let cell = u16::from_le_bytes([a, b]);
                if usize::from(cell) >= cells || other >= village::COUNT {
                    return Err(format!("a border of cell {cell} to class {other}"));
                }
                Ok(Self {
                    cell,
                    other,
                    from,
                    to,
                })
            })
            .collect()
    }
}

/// A chunk's layer's bytes (`chunk_cells` cells a side).
pub(super) fn layer_bytes(chunk_cells: usize) -> usize {
    (chunk_cells * SUB).pow(2) / 2
}

/// A layer as read, if every cell's class is one (`format::village`).
pub(super) fn checked(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes
        .iter()
        .any(|b| b & 15 >= village::COUNT || b >> 4 >= village::COUNT)
    {
        return Err("a village layer with a class that isn't one".into());
    }
    Ok(bytes.to_vec())
}

/// What the ground of a class of the layer is (`None` for `NONE`: the cell's land use
/// decides).
pub(super) fn village_surface(class: u8) -> Option<Surface> {
    Some(match class {
        village::ASPHALT => Surface::Asphalt,
        village::PAVERS => Surface::Cobbles,
        village::GRAVEL => Surface::Gravel,
        village::LAWN => Surface::Grass,
        village::SOIL => Surface::Dirt,
        _ => return None,
    })
}

impl Chunk {
    /// Its layer's class at the grid's (`gx`, `gz`) (in full-detail cells of the
    /// rectangle, inside this chunk, whose corner is `corner`); `NONE` without a layer.
    #[inline]
    pub(super) fn village_at(&self, corner: (usize, usize), gx: f32, gz: f32, n: usize) -> u8 {
        if self.village.is_empty() {
            return NONE;
        }
        let side = n * SUB;
        let sub = |g: f32, o: usize| (((g - o as f32) * SUB as f32) as usize).min(side - 1);
        let (u, v) = (sub(gx, corner.0), sub(gz, corner.1));
        self.village[(v * side + u) / 2] >> (4 * (u % 2)) & 15
    }

    /// The most common class of the layer in its cell `c` (full detail, `n` a side);
    /// `NONE` without a layer or where most of it is none (ties to the lower class).
    pub(super) fn village_summary(&self, c: usize, n: usize) -> u8 {
        if self.village.is_empty() || self.step != 1 {
            return NONE;
        }
        let side = n * SUB;
        let (x, z) = (c % n * SUB, c / n * SUB);
        let mut count = [0u8; village::COUNT as usize];
        for v in z..z + SUB {
            for u in x..x + SUB {
                count[usize::from(self.village[(v * side + u) / 2] >> (4 * (u % 2)) & 15)] += 1;
            }
        }
        (0..village::COUNT)
            .max_by_key(|&k| (count[usize::from(k)], std::cmp::Reverse(k)))
            .unwrap_or(NONE)
    }
}

impl Terrain {
    /// The villages' ground's class at (x, z) (`format::village`): `NONE` where its chunk
    /// has no layer (or isn't here).
    pub fn village_class(&self, x: f32, z: f32) -> u8 {
        match self.locate(x, z) {
            Some((chunk, gx, gz)) => {
                chunk.village_at(self.chunk_corner(chunk), gx, gz, self.chunk_cells)
            }
            None => NONE,
        }
    }

    /// What the land (no road, lot, drive or patch on it) at (x, z) is: the villages'
    /// layer's class where there is one, else its cell's land use.
    pub(super) fn land_surface_at(&self, x: f32, z: f32) -> Surface {
        let Some((chunk, gx, gz)) = self.locate(x, z) else {
            return land_surface(MEADOW);
        };
        let corner = self.chunk_corner(chunk);
        let class = chunk.village_at(corner, gx, gz, self.chunk_cells);
        village_surface(class).unwrap_or_else(|| land_surface(self.class_in(chunk, gx, gz)))
    }

    /// Chunk `index`'s layer as it's drawn (`shaders/ground.wesl`), if it has one and is
    /// here: per cell, 4 bytes added to `out`, its class (low 4 bits), the class beyond the
    /// line through it (the next 3), whether it has neither a line nor all its neighbours'
    /// class (the 8th; only where lines are), the line's two ends.
    pub fn village_texels(&self, index: usize, out: &mut Vec<u8>) -> bool {
        let Some(chunk) = (self.chunk_here(index)).filter(|c| !c.village.is_empty()) else {
            return false;
        };
        let start = out.len();
        out.extend((chunk.village.iter()).flat_map(|b| [b & 15, 0, 0, 0, b >> 4, 0, 0, 0]));
        if chunk.borders.is_empty() {
            return true;
        }
        let texels = &mut out[start..];
        for b in &chunk.borders {
            let texel = &mut texels[4 * usize::from(b.cell)..][..4];
            texel[0] |= b.other << 4;
            (texel[1], texel[2]) = (b.from, b.to);
        }
        let side = self.village_side();
        let plain = |t: &[u8], k: usize| (t[4 * k + 1] == t[4 * k + 2]).then_some(t[4 * k] & 15);
        for k in 0..side * side {
            let Some(own) = plain(texels, k) else {
                continue;
            };
            let near = [
                (k % side > 0).then(|| k - 1),
                (k % side + 1 < side).then_some(k + 1),
                k.checked_sub(side),
                (k + side < side * side).then_some(k + side),
            ];
            let other = |k| plain(texels, k).is_some_and(|c| c != own);
            if near.into_iter().flatten().any(other) {
                texels[4 * k] |= 128;
            }
        }
        true
    }

    /// Whether chunk `index` has a layer and is here.
    pub fn has_village_layer(&self, index: usize) -> bool {
        self.chunk_here(index)
            .is_some_and(|c| !c.village.is_empty())
    }

    /// Whether chunk `index` has lines for its layer's borders: the parcel map is traced.
    pub fn has_village_borders(&self, index: usize) -> bool {
        self.chunk_here(index)
            .is_some_and(|c| !c.borders.is_empty())
    }

    /// A layer's cells a chunk's side.
    pub fn village_side(&self) -> usize {
        self.chunk_cells * SUB
    }

    /// Whether any chunk here has a layer of the villages' ground.
    pub fn has_village_ground(&self) -> bool {
        (0..self.chunk_count())
            .filter_map(|c| self.chunk(c))
            .any(|c| !c.village.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::{Car, CarSetup};
    use crate::sim::{STEP, step_car};

    /// Baunach's old town (x, z, side; m), as the bake's pictures of it.
    const BAUNACH: (f32, f32, f32) = (300.0, 2740.0, 400.0);

    /// Gerach's villages have their ground at half a metre, every class of it; Baunach's
    /// old town is mostly paved, with gardens.
    #[test]
    fn gerachs_villages_have_their_ground_at_half_a_metre() {
        let terrain = Terrain::baked_whole();
        let layers = (0..terrain.chunk_count())
            .filter_map(|c| terrain.chunk(c))
            .filter(|c| !c.village.is_empty())
            .count();
        assert!(layers > 300, "{layers} chunks with a layer");
        let mut count = [0usize; village::COUNT as usize];
        let (x0, z0, side) = BAUNACH;
        let steps = (side / 0.5) as usize;
        for j in 0..steps {
            for i in 0..steps {
                let (x, z) = (x0 + (i as f32 + 0.5) * 0.5, z0 + (j as f32 + 0.5) * 0.5);
                count[usize::from(terrain.village_class(x, z))] += 1;
            }
        }
        println!("Baunach's cells by class: {count:?}");
        // (Bare soil only somewhere on the map: an old town's yards may have none.)
        let soil = usize::from(village::SOIL);
        assert!(
            (1..count.len()).all(|k| k == soil || count[k] > 100),
            "{count:?}"
        );
        let bare = (0..terrain.chunk_count())
            .filter(|&c| terrain.chunk(c).is_some_and(|c| !c.village.is_empty()))
            .any(|c| {
                let (lo, hi) = terrain.chunk_bounds(c);
                let side = (hi.x - lo.x) as usize;
                (0..side * side).any(|k| {
                    let p = lo + Vec2::new((k % side) as f32 + 0.5, (k / side) as f32 + 0.5);
                    terrain.village_class(p.x, p.y) == village::SOIL
                })
            });
        assert!(bare, "no bare soil in any village");
        let paved = count[usize::from(village::ASPHALT)] + count[usize::from(village::PAVERS)];
        assert!(paved > count[usize::from(village::GRAVEL)], "{count:?}");
    }

    /// Where the layer has a class, the land drives as it (off the roads, lots, drives and
    /// patches); a car standing on a gravel yard has gravel under every wheel, one on a
    /// paved yard paving.
    #[test]
    fn a_wheel_on_a_gravel_yard_or_a_paved_one_drives_on_it() {
        let terrain = Terrain::baked();
        let (x0, z0, side) = BAUNACH;
        // The first spot (on a grid) with nothing but `surface` by the layer 2.5 m round it
        // (the wheels' reach) where a car stands on its four wheels after a second (the
        // layer goes on under houses: a car put in one is thrown off).
        let stand = |want: &dyn Fn(Surface) -> bool| {
            let free = |x: f32, z: f32| {
                (-5..=5).all(|v| {
                    (-5..=5).all(|u| {
                        let (px, pz) = (x + u as f32 * 0.5, z + v as f32 * 0.5);
                        want(terrain.surface(px, pz))
                            && village_surface(terrain.village_class(px, pz)).is_some_and(want)
                    })
                })
            };
            (0..(side / 2.0) as usize)
                .flat_map(|j| (0..(side / 2.0) as usize).map(move |i| (i, j)))
                .map(|(i, j)| (x0 + i as f32 * 2.0, z0 + j as f32 * 2.0))
                .filter(|&(x, z)| free(x, z))
                .find_map(|(x, z)| {
                    let mut car = Car::spawn_at(CarSetup::default(), &terrain, x, z, 0.0);
                    for _ in 0..60 {
                        step_car(&mut car, &terrain, STEP);
                    }
                    let on = car.corners.iter().all(|c| c.contact.is_some());
                    on.then_some((x, z, car))
                })
                .unwrap_or_else(|| panic!("no such spot in Baunach"))
        };
        for (what, want) in [
            (
                "gravel",
                &(|s: Surface| s == Surface::Gravel) as &dyn Fn(Surface) -> bool,
            ),
            ("paving", &|s: Surface| {
                matches!(s, Surface::Asphalt | Surface::Cobbles)
            }),
        ] {
            let (x, z, car) = stand(want);
            assert!(village_surface(terrain.village_class(x, z)).is_some_and(want));
            for corner in &car.corners {
                let surface = corner.contact.unwrap().surface;
                assert!(want(surface), "{what} at ({x}, {z}): {surface:?}");
            }
        }
    }

    /// A layer's lookups are whole numbers made of the grid's coordinates: the same class
    /// at the same place on a map in groups and read whole, and nothing past its cells.
    #[test]
    fn the_layer_reads_the_same_on_the_whole_map_and_in_groups() {
        let (whole, streamed) = (Terrain::baked_whole(), Terrain::baked());
        let (x0, z0, side) = BAUNACH;
        for k in 0..20_000 {
            let (x, z) = (x0 + hash(k * 2) * side, z0 + hash(k * 2 + 1) * side);
            assert_eq!(whole.village_class(x, z), streamed.village_class(x, z));
            assert_eq!(whole.surface(x, z), streamed.surface(x, z));
        }
        // The cells' borders: each side of one is its own cell.
        let chunk = (0..whole.chunk_count())
            .find_map(|c| whole.chunk(c).filter(|c| !c.village.is_empty()))
            .unwrap();
        let (cx, cz) = whole.chunk_corner(chunk);
        let n = whole.chunk_cells;
        let lo = whole.layout.lo;
        for v in 0..n * SUB {
            for u in 0..n * SUB {
                let x = lo.x + (cx as f32 + (u as f32 + 0.5) / SUB as f32) * whole.cell;
                let z = lo.y + (cz as f32 + (v as f32 + 0.5) / SUB as f32) * whole.cell;
                let packed = chunk.village[(v * n * SUB + u) / 2] >> (4 * (u % 2)) & 15;
                assert_eq!(whole.village_class(x, z), packed, "({u}, {v})");
            }
        }
    }

    #[test]
    fn borders_pack_and_unpack() {
        let borders = [[3, 0, 4, 9, 200], [4, 0, 2, 72, 137], [1, 7, 4, 0, 128]];
        let packed = village::packed(&borders);
        assert_eq!(packed[..6], [3, 1, 253, 0, 0, 6]);
        assert_eq!(village::unpacked(&packed), borders);
        assert!(village::unpacked(&village::packed(&[])).is_empty());
    }

    /// A point of a cell's rim (`village::RIM`), as the shader has it.
    fn on_rim(at: u8) -> (f32, f32) {
        let t = f32::from(at & 63) / village::RIM as f32;
        match at >> 6 {
            0 => (t, 0.0),
            1 => (1.0, t),
            2 => (1.0 - t, 1.0),
            _ => (0.0, 1.0 - t),
        }
    }

    /// Where the parcel map is traced, a border's line through a cell has the cell's own
    /// class where its middle is, goes on in the next cell, and is drawn (a texel's ends);
    /// a chunk without lines is drawn from its classes alone.
    #[test]
    fn the_traced_grounds_borders_run_on_from_cell_to_cell() {
        let terrain = Terrain::baked_whole();
        let side = terrain.village_side();
        let mut texels = Vec::new();
        let (mut ends, mut joined, mut bordered) = (0, 0, 0);
        for index in 0..terrain.chunk_count() {
            texels.clear();
            if !terrain.village_texels(index, &mut texels) {
                continue;
            }
            assert_eq!(texels.len(), 4 * side * side);
            if !terrain.has_village_borders(index) {
                assert!((texels.as_chunks::<4>().0.iter()).all(|t| t[0] < village::COUNT));
                continue;
            }
            bordered += 1;
            let mut count = std::collections::HashMap::new();
            for border in &terrain.chunk(index).unwrap().borders {
                let k = usize::from(border.cell);
                let texel = &texels[4 * k..][..4];
                let own = texel[0] & 15;
                assert!(own != border.other && own != NONE && border.other != NONE);
                assert_eq!(
                    [texel[0] >> 4, texel[1], texel[2]],
                    [border.other, border.from, border.to]
                );
                let (a, b) = (on_rim(border.from), on_rim(border.to));
                let middle = (b.0 - a.0) * (0.5 - a.1) - (b.1 - a.1) * (0.5 - a.0);
                assert!(middle >= -1e-3, "{border:?}: its middle is beyond it");
                for p in [a, b] {
                    let whole = |v: f32| (v * village::RIM as f32).round() as i32;
                    let at = (
                        whole((k % side) as f32 + p.0),
                        whole((k / side) as f32 + p.1),
                    );
                    // (At the chunk's rim the next is another chunk's.)
                    if [at.0, at.1]
                        .iter()
                        .all(|&v| v > 0 && v < whole(side as f32))
                    {
                        *count.entry(at).or_insert(0) += 1;
                    }
                }
            }
            ends += count.len();
            joined += count.values().filter(|&&c| c > 1).count();
        }
        println!("{bordered} chunks with borders, {joined} of {ends} ends go on");
        assert!(bordered > 50, "{bordered} chunks");
        assert!(10 * joined > 9 * ends, "{joined} of {ends} ends go on");
    }
}
