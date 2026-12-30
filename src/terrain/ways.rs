//! Which way each cell's land is worked (`Chunk::ways`, only drawn, by the ground's detail:
//! `detail`): a field's furrows and rows, a lawn's mown stripes. Worked out once from the
//! whole map (`Terrain::find_ways`): when it's split for streaming, whose groups carry it, and on
//! a map read whole once drawing it asks (`Terrain::ways`), so both have the same.
//!
//! - **A field** is the land of one field class (or mown lawn) between roads, paths and other
//!   land, cut where it's narrower than about `2 · NECK` cells: what's farther than `NECK`
//!   cells from any border makes the fields, and the rest goes to the one it's nearest to.
//!   It's worked along its longest border: the way most of its border's length runs
//!   (`longest`); a lawn or graveyard near houses as most of it would be by them.
//! - **Everything else near a house** (within `ROUND_HOUSE`) is mown by the nearest house:
//!   along its longer side, on a slope along the side that goes up and down it.

use std::collections::BTreeMap;
use std::f32::consts::PI;

use super::format::class::*;
use super::*;
use crate::maths;

/// How many ways there are, over half a turn (from +x towards +z).
pub const WAYS: u8 = 64;
/// A cell worked no way.
pub(super) const NO_WAY: u8 = u8::MAX;
/// A field narrower than about twice this many cells is cut in two there.
const NECK: u8 = 3;
/// A house's lawns reach this far from its middle (m).
const ROUND_HOUSE: f32 = 40.0;
/// A house on land steeper than this (a slope) has its lawns mown up and down.
const SLOPE: f32 = 0.06;
/// How many cells `Cells::blocks` counts by.
const BLOCK: usize = 128;
/// The border's direction is read from the cells this far round (cells).
const LOOK: i32 = 3;

/// Whether land of `class` is worked by the field (else by the house near it).
pub(super) fn by_field(class: u8) -> bool {
    matches!(class, FARMLAND..=GREEN_CROP | LAWN | CEMETERY)
}

/// A chunk's ways as read, if every one is one.
pub(super) fn checked(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.iter().any(|&way| way >= WAYS && way != NO_WAY) {
        return Err("land worked a way that isn't one".into());
    }
    Ok(bytes.to_vec())
}

/// The way (0..`WAYS`) nearest to `along`.
fn way_of(along: Vec2) -> u8 {
    let half = maths::atan2(along.y, along.x).rem_euclid(PI);
    (half / PI * f32::from(WAYS)).round() as u8 % WAYS
}

/// All cells of the map in one row: the chunks' (`Terrain::chunks`) one after another.
struct Cells<'a> {
    terrain: &'a Terrain,
    /// Each chunk's first cell.
    starts: Vec<u32>,
    /// The chunk of every `BLOCK`th cell (`place` goes on from it).
    blocks: Vec<u32>,
    classes: Vec<u8>,
}

/// A cell: its chunk (its place in `Terrain::chunks`) and its place there.
#[derive(Clone, Copy)]
struct Place {
    chunk: usize,
    x: usize,
    z: usize,
}

impl<'a> Cells<'a> {
    fn new(terrain: &'a Terrain) -> Self {
        let mut starts = Vec::with_capacity(terrain.chunks.len() + 1);
        let mut classes = Vec::new();
        for chunk in terrain.chunks.iter() {
            starts.push(classes.len() as u32);
            classes.extend_from_slice(&chunk.classes);
        }
        starts.push(classes.len() as u32);
        let mut chunk = 0;
        let blocks = (0..classes.len().div_ceil(BLOCK) as u32)
            .map(|b| {
                while starts[chunk + 1] <= b * BLOCK as u32 {
                    chunk += 1;
                }
                chunk as u32
            })
            .collect();
        Self {
            terrain,
            starts,
            blocks,
            classes,
        }
    }

    fn place(&self, cell: u32) -> Place {
        let mut chunk = self.blocks[cell as usize / BLOCK] as usize;
        while self.starts[chunk + 1] <= cell {
            chunk += 1;
        }
        let k = (cell - self.starts[chunk]) as usize;
        let m = self.side(chunk);
        Place {
            chunk,
            x: k % m,
            z: k / m,
        }
    }

    /// The cells a side of a chunk.
    fn side(&self, chunk: usize) -> usize {
        self.terrain.chunk_cells / self.terrain.chunks[chunk].step
    }

    /// The cell with the full-detail cell (`x`, `z`) of the rectangle, if on the map.
    #[inline]
    fn at(&self, x: i32, z: i32) -> Option<u32> {
        let t = self.terrain;
        if x < 0 || z < 0 || x as usize >= t.cells_x || z as usize >= t.cells_z {
            return None;
        }
        let (x, z, n) = (x as usize, z as usize, t.chunk_cells);
        let index = z / n * t.chunks_x() + x / n;
        if !t.layout.has_index(index) {
            return None;
        }
        let slot = t.layout.table[index] as usize;
        let step = t.chunks[slot].step;
        Some(self.starts[slot] + (z % n / step * (n / step) + x % n / step) as u32)
    }

    /// The cells beside `cell` along x and z (across a side to a finer chunk each once), `None`
    /// for the map's edge.
    #[inline]
    fn beside(&self, cell: u32, p: Place, mut f: impl FnMut(Option<u32>)) {
        let m = self.side(p.chunk);
        let side = |inside: bool, to: i64, dx: i32, dz: i32, f: &mut dyn FnMut(Option<u32>)| {
            if inside {
                f(Some((i64::from(cell) + to) as u32));
                return;
            }
            let chunk = &self.terrain.chunks[p.chunk];
            let s = chunk.step as i32;
            let (x0, z0) = self.terrain.chunk_corner(chunk);
            let (x, z) = (x0 as i32 + p.x as i32 * s, z0 as i32 + p.z as i32 * s);
            let mut last = None;
            for k in 0..s {
                let at = match (dx, dz) {
                    (0, -1) => self.at(x + k, z - 1),
                    (0, _) => self.at(x + k, z + s),
                    (-1, _) => self.at(x - 1, z + k),
                    _ => self.at(x + s, z + k),
                };
                if k == 0 || at != last {
                    f(at);
                }
                last = at;
            }
        };
        side(p.x > 0, -1, -1, 0, &mut f);
        side(p.x + 1 < m, 1, 1, 0, &mut f);
        side(p.z > 0, -(m as i64), 0, -1, &mut f);
        side(p.z + 1 < m, m as i64, 0, 1, &mut f);
    }

    /// The cells under roads, paths and waterways on the ground.
    fn roads(&self) -> Vec<bool> {
        let t = self.terrain;
        let mut under = vec![false; self.classes.len()];
        for road in t.roads.iter().filter(|road| !road.bridge) {
            let half = road.widest() / 2.0;
            let across = (2.0 * half / t.cell).ceil().max(1.0) as i32;
            for pair in road.points.windows(2) {
                let d = pair[1] - pair[0];
                let aside = d.normalize_or_zero().perp();
                let steps = (2.0 * d.length() / t.cell).ceil().max(1.0) as i32;
                for i in 0..=steps {
                    for j in 0..=across {
                        let off = half * (2.0 * j as f32 / across as f32 - 1.0);
                        let p = pair[0] + d * (i as f32 / steps as f32) + aside * off;
                        let q = ((p - t.layout.lo) / t.cell).floor().as_ivec2();
                        if let Some(cell) = self.at(q.x, q.y) {
                            under[cell as usize] = true;
                        }
                    }
                }
            }
        }
        under
    }

    /// The fields (see the module's head): each cell's number, `u32::MAX` for land of none, and
    /// how many there are.
    fn fields(&self) -> (Vec<u32>, usize) {
        const NONE: u32 = u32::MAX;
        let under = self.roads();
        let count = self.classes.len();
        let class = |cell: u32| self.classes[cell as usize];
        // How far in from a border each cell is (rings of cells; 0: not known, deeper).
        let mut ring = vec![0u8; count];
        let mut front = Vec::new();
        for cell in 0..count as u32 {
            if !by_field(class(cell)) || under[cell as usize] {
                continue;
            }
            let mut border = false;
            self.beside(cell, self.place(cell), |to| {
                border |= to.is_none_or(|to| class(to) != class(cell) || under[to as usize]);
            });
            if border {
                ring[cell as usize] = 1;
                front.push(cell);
            }
        }
        for r in 2..=NECK {
            let mut next = Vec::new();
            for &cell in &front {
                self.beside(cell, self.place(cell), |to| {
                    let Some(to) = to else { return };
                    if class(to) == class(cell) && !under[to as usize] && ring[to as usize] == 0 {
                        ring[to as usize] = r;
                        next.push(to);
                    }
                });
            }
            front = next;
        }
        let mut field = vec![NONE; count];
        let mut fields = 0u32;
        // What's joined to `from` among the cells `of` says, made a new field (added to `all`).
        let mut join =
            |from: u32, field: &mut [u32], all: &mut Vec<u32>, of: &dyn Fn(u32) -> bool| {
                let first = all.len();
                field[from as usize] = fields;
                all.push(from);
                let mut k = first;
                while let Some(&cell) = all.get(k) {
                    k += 1;
                    self.beside(cell, self.place(cell), |to| {
                        let Some(to) = to else { return };
                        if field[to as usize] == NONE && class(to) == class(cell) && of(to) {
                            field[to as usize] = fields;
                            all.push(to);
                        }
                    });
                }
                fields += 1;
            };
        // Each field goes on into land of its class that has none and `of` says, ring by ring.
        let grow = |field: &mut [u32], all: &mut Vec<u32>, of: &dyn Fn(u32) -> bool| {
            let mut k = 0;
            while let Some(&cell) = all.get(k) {
                k += 1;
                self.beside(cell, self.place(cell), |to| {
                    let Some(to) = to else { return };
                    if field[to as usize] == NONE && class(to) == class(cell) && of(to) {
                        field[to as usize] = field[cell as usize];
                        all.push(to);
                    }
                });
            }
        };
        let open = |cell: u32| by_field(class(cell)) && !under[cell as usize];
        let deep = |cell: u32| open(cell) && ring[cell as usize] == 0;
        let mut all = Vec::new();
        let without = |field: &[u32], of: &dyn Fn(u32) -> bool| -> Vec<u32> {
            (0..count as u32)
                .filter(|&cell| field[cell as usize] == NONE && of(cell))
                .collect()
        };
        for cell in without(&field, &deep) {
            if field[cell as usize] == NONE {
                join(cell, &mut field, &mut all, &deep);
            }
        }
        grow(&mut field, &mut all, &open);
        // What has no deep cell is one by itself; last what's under the roads (beside one some of
        // its cells show).
        for cell in without(&field, &open) {
            if field[cell as usize] == NONE {
                join(cell, &mut field, &mut all, &open);
            }
        }
        grow(&mut field, &mut all, &|_| true);
        (field, fields as usize)
    }

    /// Each field's way (`longest`): `NO_WAY` for one without a border.
    fn field_ways(&self, field: &[u32], fields: usize) -> Vec<u8> {
        let mut lengths = vec![[0.0f32; WAYS as usize]; fields];
        for cell in 0..self.classes.len() as u32 {
            let own = field[cell as usize];
            if own == u32::MAX {
                continue;
            }
            let p = self.place(cell);
            let mut border = false;
            self.beside(cell, p, |to| {
                border |= to.is_none_or(|to| field[to as usize] != own);
            });
            if !border {
                continue;
            }
            // Which way the border runs: across the way to where the field is, round here.
            let chunk = &self.terrain.chunks[p.chunk];
            let (s, (x0, z0)) = (chunk.step as i32, self.terrain.chunk_corner(chunk));
            let (x, z) = (x0 as i32 + p.x as i32 * s, z0 as i32 + p.z as i32 * s);
            let mut inwards = IVec2::ZERO;
            for j in -LOOK..=LOOK {
                for i in -LOOK..=LOOK {
                    let at = self.at(x + i * s, z + j * s);
                    if at.is_some_and(|c| field[c as usize] == own) {
                        inwards += IVec2::new(i, j);
                    }
                }
            }
            // (Round a tip or in a strip as wide as it looks there's no telling.)
            if inwards.length_squared() < 8 * 8 {
                continue;
            }
            let way = way_of(inwards.as_vec2().perp());
            lengths[own as usize][usize::from(way)] += s as f32;
        }
        lengths.iter().map(longest).collect()
    }

    /// For each cell near a house the way it's mown (`NO_WAY` elsewhere).
    fn house_ways(&self) -> Vec<u8> {
        let t = self.terrain;
        let mut ways = vec![NO_WAY; self.classes.len()];
        let mut nearest = vec![ROUND_HOUSE * ROUND_HOUSE; self.classes.len()];
        for house in t.buildings.iter() {
            let Some(fit) = crate::buildings::Footprint::fit(&house.outline) else {
                continue;
            };
            let grid = |p: Vec2| ((p - t.layout.lo) / t.cell).floor().as_ivec2();
            let (lo, hi) = (
                grid(fit.center - ROUND_HOUSE),
                grid(fit.center + ROUND_HOUSE),
            );
            let height = |d: Vec2| t.covered_near(fit.center + d);
            let reach = ROUND_HOUSE / 2.0;
            let fall = Vec2::new(
                height(Vec2::X * reach) - height(Vec2::NEG_X * reach),
                height(Vec2::Y * reach) - height(Vec2::NEG_Y * reach),
            ) / (2.0 * reach);
            let along = if fall.length() > SLOPE
                && fall.dot(fit.axis.perp()).abs() > fall.dot(fit.axis).abs()
            {
                fit.axis.perp()
            } else {
                fit.axis
            };
            let way = way_of(along);
            for z in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let Some(cell) = self.at(x, z) else { continue };
                    let p = t.layout.lo + (Vec2::new(x as f32, z as f32) + 0.5) * t.cell;
                    let away = p.distance_squared(fit.center);
                    if away < nearest[cell as usize] {
                        nearest[cell as usize] = away;
                        ways[cell as usize] = way;
                    }
                }
            }
        }
        ways
    }
}

/// The way most of a border runs, from the length of it running each way: the peak of the
/// lengths taken together a few ways wide, and the middle of what's round it.
fn longest(lengths: &[f32; WAYS as usize]) -> u8 {
    const W: i32 = WAYS as i32;
    const WIDE: i32 = 4;
    let at = |k: i32| lengths[k.rem_euclid(W) as usize];
    let near = |k: i32| {
        (-WIDE..=WIDE)
            .map(|d| at(k + d) * (WIDE + 1 - d.abs()) as f32)
            .sum::<f32>()
    };
    let peak = (0..W).fold(0, |best, k| if near(k) > near(best) { k } else { best });
    let total: f32 = (-WIDE..=WIDE).map(|d| at(peak + d)).sum();
    if total <= 0.0 {
        return NO_WAY;
    }
    let off: f32 = (-WIDE..=WIDE).map(|d| at(peak + d) * d as f32).sum();
    (peak + (off / total).round() as i32).rem_euclid(W) as u8
}

impl Terrain {
    /// The way each cell of each chunk (as `chunks`) is worked, 0..`WAYS`, or `NO_WAY`
    /// (see the module's head): of a map read whole.
    pub(super) fn find_ways(&self) -> Vec<Vec<u8>> {
        let _span = crate::profile_span!("map: ways");
        let cells = Cells::new(self);
        let (field, fields) = cells.fields();
        let mut worked = cells.field_ways(&field, fields);
        let mut ways = cells.house_ways();
        // A lawn (and what has no border to tell a way by) goes by the house most of it is
        // nearest to.
        let mut houses: BTreeMap<u32, [u32; WAYS as usize]> = BTreeMap::new();
        for ((&way, &field), &class) in ways.iter().zip(&field).zip(&cells.classes) {
            if way != NO_WAY && field != u32::MAX {
                let lawn = matches!(class, LAWN | CEMETERY);
                if lawn || worked[field as usize] == NO_WAY {
                    houses.entry(field).or_insert([0; _])[usize::from(way)] += 1;
                }
            }
        }
        for (field, counts) in houses {
            let most = (0..WAYS).max_by_key(|&way| (counts[usize::from(way)], WAYS - way));
            worked[field as usize] = most.unwrap_or(NO_WAY);
        }
        for (way, &field) in ways.iter_mut().zip(&field) {
            if let Some(&worked) = worked.get(field as usize) {
                *way = worked;
            }
        }
        (cells.starts.windows(2))
            .map(|w| {
                let own = &ways[w[0] as usize..w[1] as usize];
                if own.iter().all(|&way| way == NO_WAY) {
                    Vec::new()
                } else {
                    own.to_vec()
                }
            })
            .collect()
    }

    /// The land's height at the grid's vertex nearest `p`.
    fn covered_near(&self, p: Vec2) -> f32 {
        let q = ((p - self.layout.lo) / self.cell).round().max(Vec2::ZERO);
        let (x, z) = (q.x as usize, q.y as usize);
        self.vertex(x.min(self.cells_x), z.min(self.cells_z)).y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::stream::tests::{gerach, streamed};

    /// A field is worked along its longest border, whatever its other sides do; without a
    /// border no way.
    #[test]
    fn a_field_is_worked_along_its_longest_border() {
        let mut lengths = [0.0; WAYS as usize];
        assert_eq!(longest(&lengths), NO_WAY);
        // The long side wobbles about 63 (over the wrap), the short ones lie at 20 and 40.
        for (way, length) in [(62, 40.0), (63, 60.0), (0, 40.0), (20, 90.0), (40, 80.0)] {
            lengths[way] = length;
        }
        assert_eq!(longest(&lengths), 63);
    }

    /// Two ploughed fields made up of a map of grass, one along x and one along z, joined by a
    /// neck: each has one way all over, its own, across the chunks; a strip too narrow for a
    /// field of its own is one all the same.
    #[test]
    fn fields_joined_by_a_neck_are_worked_each_its_own_way() {
        let mut terrain = Terrain::flat();
        let (n, w) = (terrain.chunk_cells, terrain.chunks_x());
        // (x and z from, to: cells of the rectangle.)
        let long = [10..150, 20..60];
        let tall = [100..130, 64..200];
        let neck = [110..114, 60..64];
        let strip = [160..240, 100..104];
        for chunk in terrain.chunks_mut() {
            let chunk = std::sync::Arc::make_mut(chunk);
            let (x0, z0) = (chunk.index % w * n, chunk.index / w * n);
            chunk.step = 1;
            chunk.classes = (0..n * n)
                .map(|k| {
                    let (x, z) = (x0 + k % n, z0 + k / n);
                    let ploughed = [&long, &tall, &neck, &strip]
                        .iter()
                        .any(|[xs, zs]| xs.contains(&x) && zs.contains(&z));
                    if ploughed { PLOUGHED } else { MEADOW }
                })
                .collect();
        }
        let ways = terrain.find_ways();
        let at = |x: usize, z: usize| {
            let chunk = &ways[z / n * w + x / n];
            chunk.get(z % n * n + x % n).copied().unwrap_or(NO_WAY)
        };
        let all = |[xs, zs]: &[std::ops::Range<usize>; 2]| -> std::collections::BTreeSet<u8> {
            (zs.clone())
                .flat_map(|z| xs.clone().map(move |x| (x, z)))
                .map(|(x, z)| at(x, z))
                .collect()
        };
        assert_eq!(all(&long), [0].into());
        assert_eq!(all(&tall), [WAYS / 2].into());
        assert_eq!(all(&strip), [0].into());
        assert!(all(&neck).is_subset(&[0, WAYS / 2].into()));
        assert_eq!(at(5, 5), NO_WAY);
    }

    /// Every field of Gerach has one way all over, whichever chunks and groups it's in, nearly
    /// all have one, and they aren't all the same; the split map's chunks have the whole
    /// map's ways.
    #[test]
    fn gerachs_fields_have_one_way_each_the_same_from_the_split_map() {
        let (whole, _) = gerach();
        let cells = Cells::new(whole);
        let (field, fields) = cells.fields();
        let mut way_of_field = vec![None; fields];
        let (mut chunks_of_field, mut worked) = (vec![0u32; fields], 0);
        for (slot, chunk) in whole.chunks.iter().enumerate() {
            let ways = whole.ways(chunk);
            let own = &field[cells.starts[slot] as usize..cells.starts[slot + 1] as usize];
            let mut last = u32::MAX;
            for (k, &f) in own.iter().enumerate().filter(|(_, f)| **f != u32::MAX) {
                let way = ways.get(k).copied().unwrap_or(NO_WAY);
                assert!(way < WAYS || way == NO_WAY);
                worked += u32::from(way != NO_WAY);
                chunks_of_field[f as usize] += u32::from(f != last);
                last = f;
                let first = *way_of_field[f as usize].get_or_insert(way);
                assert_eq!(way, first, "field {f} in chunk {}", chunk.index);
            }
        }
        let land = field.iter().filter(|&&f| f != u32::MAX).count();
        println!("{fields} fields, {worked} of {land} cells worked some way");
        assert!(worked as usize > land * 99 / 100);
        let kinds: std::collections::BTreeSet<_> = way_of_field.iter().flatten().collect();
        assert!(kinds.len() > 40, "{kinds:?}");
        assert!(chunks_of_field.iter().any(|&chunks| chunks > 20));
        for g in whole.groups().into_iter().step_by(40) {
            let part = streamed(|h| h == g);
            for index in whole.group_chunks(g) {
                let (a, b) = (whole.chunk(index).unwrap(), part.chunk(index).unwrap());
                assert!(whole.ways(a) == part.ways(b), "chunk {index}");
            }
        }
    }

    /// How long the whole map's ways take. `cargo test --profile release-dev ways_cost --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ways_cost() {
        let terrain = Terrain::baked_whole();
        let start = std::time::Instant::now();
        let ways = terrain.find_ways();
        let bytes: usize = ways.iter().map(Vec::len).sum();
        println!("{bytes} cells in {:?}", start.elapsed());
    }
}
