//! The ground as the aerial photo shows it (`photo.rs`), on the bake's grid: what the
//! fields' strips (`strips.rs`) and the ground's tint come from.
//!
//! - **Read** (`Ground::read`): per cell of the map's chunks the photo's cell its middle
//!   is in.
//! - **Masked** (`Ground::mask`): what isn't the ground: cells under houses (the map's and
//!   the survey's footprints), crowns and hedges (`ROOM` round them) and roads (`ROAD_ROOM`
//!   past their edges), and shaded cells (`photo::Cell::shaded`) within `SHADOW` of
//!   something tall (those, the forest and scrub): a shadow on a field isn't its colour.
//! - **Filled** (`Ground::fill`): a masked cell takes its neighbours' mean colour, of the
//!   same kind of land (`group`), out to `FILL` cells; what's left has no photo.
//! - **Tint** (`Ground::tint`): per cell how its photo differs from the mean photo of its
//!   class over the map (`references`): its brightness (linear, in parts of a stop)
//!   and its greenness (green less red over the sum, linear; `format::tint`). The game
//!   draws a share of that over the class's colour (`mesh::tinted`). None for the forest, the
//!   water and what's paved (the game draws them as their own).

use crate::format::{class, tint};
use crate::photo::{self, Cell, Photo};
use crate::strips::{self, Field};
use crate::{CELL, CHUNK_CELLS, Point};

/// A meadow of this many cells or more (0.4 ha) whose photo is brown soil (redder than
/// green, darker than a dry meadow) is marked for the map's editing.
pub const LOOKS_PLOUGHED: (usize, fn([f32; 3]) -> bool) = (1000, |[r, g, b]| {
    let sum = (r + g + b).max(1.0);
    (g - r) / sum < -0.02 && sum / 3.0 < 115.0
});
/// Houses, crowns and hedges mask this far round them (m): their eaves, the photo's lean.
const ROOM: f64 = 1.0;
/// Roads mask this far past their edges (m): the verge's cells half on the asphalt.
const ROAD_ROOM: f64 = 1.0;
/// A shaded cell this near something tall is in its shadow (cells).
const SHADOW: i64 = 6;
/// A masked cell is filled from this far at most (cells).
const FILL: usize = 30;
/// A field split by the photo needs it for this share of its cells at least.
const COVERED: f64 = 0.5;

/// A cell's photo: its colour and whether it's the photo's, shaded or filled in.
#[derive(Clone, Copy, Default)]
struct Px {
    rgb: [u8; 3],
    flags: u8,
}

const PHOTO: u8 = 1;
const SHADED: u8 = 2;
const FILLED: u8 = 4;

impl Px {
    fn known(self) -> bool {
        self.flags & (PHOTO | FILLED) != 0
    }
}

/// What stands on the ground, in the bake's metres.
pub struct Tall<'a> {
    /// Houses' outlines (closed rings).
    pub outlines: Vec<&'a [Point]>,
    /// Crowns: middle and radius.
    pub discs: Vec<(Point, f64)>,
    /// Hedges: line and half width.
    pub hedges: Vec<(&'a [Point], f64)>,
    /// Roads (not tall): line and half width.
    pub roads: Vec<(&'a [Point], f64)>,
}

/// The photo on the map's chunks.
pub struct Ground {
    cells_x: usize,
    cells_z: usize,
    chunks_x: usize,
    lo: Point,
    /// Per chunk of the rectangle on the map, its cells (row-major).
    chunks: Vec<Option<Box<[Px]>>>,
}

/// A bit per cell of the rectangle.
struct Bits(Vec<u64>);

impl Bits {
    fn new(n: usize) -> Self {
        Self(vec![0; n.div_ceil(64)])
    }
    fn set(&mut self, k: usize) {
        self.0[k / 64] |= 1 << (k % 64);
    }
    fn get(&self, k: usize) -> bool {
        self.0[k / 64] >> (k % 64) & 1 != 0
    }
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dz * dz;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dz)
}

/// sRGB (0–255) to linear.
fn linear(v: f32) -> f32 {
    let v = v / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// A colour's brightness and greenness (linear).
fn looks(rgb: [u8; 3]) -> (f32, f32) {
    let [r, g, b] = rgb.map(|v| linear(f32::from(v)));
    let sum = (r + g + b).max(1e-4);
    (sum / 3.0, (g - r) / sum)
}

impl Ground {
    /// The photo's cells under the map's chunks (`on`: whether a chunk of the rectangle
    /// is on the map); `east`, `north`: the frame's centre in UTM.
    pub fn read(
        (east, north): Point,
        lo: Point,
        (cells_x, cells_z): (usize, usize),
        on: &dyn Fn(usize) -> bool,
    ) -> Result<Self, crate::Error> {
        let chunks_x = cells_x / CHUNK_CELLS;
        let count = chunks_x * (cells_z / CHUNK_CELLS);
        let mut ground = Ground {
            cells_x,
            cells_z,
            chunks_x,
            lo,
            chunks: (0..count)
                .map(|c| on(c).then(|| vec![Px::default(); CHUNK_CELLS * CHUNK_CELLS].into()))
                .collect(),
        };
        // The tiles under the chunks.
        let side = CHUNK_CELLS as f64 * CELL;
        let mut tiles = std::collections::BTreeSet::new();
        for c in (0..count).filter(|&c| on(c)) {
            let (x, z) = (
                lo.0 + (c % chunks_x) as f64 * side,
                lo.1 + (c / chunks_x) as f64 * side,
            );
            let km = |v: f64| (v / photo::TILE).floor() as i64;
            for e in km(east + x)..=km(east + x + side - 0.01) {
                for n in km(north - z - side + 0.01)..=km(north - z) {
                    tiles.insert((e, n));
                }
            }
        }
        let tiles: Vec<(i64, i64)> = tiles.into_iter().collect();
        photo::photos(&tiles, |tile, photo| {
            ground.take(tile, photo, (east, north))
        })?;
        Ok(ground)
    }

    /// Takes a tile's cells for the cells whose middles are on it.
    fn take(&mut self, (e, n): (i64, i64), photo: &Photo, (east, north): Point) {
        let (west, top) = (e as f64 * photo::TILE, (n + 1) as f64 * photo::TILE);
        // The grid's cells whose middles are on the tile.
        let range = |from: f64, to: f64, lo: f64, count: usize| {
            let first = ((from - lo) / CELL - 0.5).ceil().max(0.0) as usize;
            let last = (((to - lo) / CELL - 0.5).ceil().max(0.0) as usize).min(count);
            first..last
        };
        let xs = range(
            west - east,
            west + photo::TILE - east,
            self.lo.0,
            self.cells_x,
        );
        let zs = range(
            north - top,
            north - top + photo::TILE,
            self.lo.1,
            self.cells_z,
        );
        for gz in zs {
            let z = self.lo.1 + (gz as f64 + 0.5) * CELL;
            let row = (((top - (north - z)) / photo::CELL) as usize).min(photo::SIDE - 1);
            for gx in xs.clone() {
                let x = self.lo.0 + (gx as f64 + 0.5) * CELL;
                let Some(px) = self.px_mut(gz * self.cells_x + gx) else {
                    continue;
                };
                let column = (((east + x - west) / photo::CELL) as usize).min(photo::SIDE - 1);
                let cell: Cell = photo.cells[row * photo::SIDE + column];
                *px = Px {
                    rgb: cell.rgb,
                    flags: PHOTO | if cell.shaded() { SHADED } else { 0 },
                };
            }
        }
    }

    fn slot(&self, k: usize) -> (usize, usize) {
        let (gx, gz) = (k % self.cells_x, k / self.cells_x);
        (
            gz / CHUNK_CELLS * self.chunks_x + gx / CHUNK_CELLS,
            gz % CHUNK_CELLS * CHUNK_CELLS + gx % CHUNK_CELLS,
        )
    }

    fn px(&self, k: usize) -> Option<Px> {
        let (c, i) = self.slot(k);
        Some(self.chunks[c].as_ref()?[i])
    }

    fn px_mut(&mut self, k: usize) -> Option<&mut Px> {
        let (c, i) = self.slot(k);
        Some(&mut self.chunks[c].as_mut()?[i])
    }

    /// The photo's colour of grid cell `k` (filled in where masked), if it has one.
    pub fn colour(&self, k: usize) -> Option<[u8; 3]> {
        self.px(k).filter(|p| p.known()).map(|p| p.rgb)
    }

    /// The cells in the box round `points` grown by `room` (grid indices' ranges).
    fn around(
        &self,
        points: &[Point],
        room: f64,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for p in points {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        let index = |v: f64, base: f64, count: usize| {
            (((v - base) / CELL).floor().max(0.0) as usize).min(count)
        };
        (
            index(lo.0 - room, self.lo.0, self.cells_x)
                ..index(hi.0 + room, self.lo.0, self.cells_x) + 1,
            index(lo.1 - room, self.lo.1, self.cells_z)
                ..index(hi.1 + room, self.lo.1, self.cells_z) + 1,
        )
    }

    fn middle(&self, gx: usize, gz: usize) -> Point {
        (
            self.lo.0 + (gx as f64 + 0.5) * CELL,
            self.lo.1 + (gz as f64 + 0.5) * CELL,
        )
    }

    /// Marks the cells within `room` of a polyline (closed: a ring, also inside it).
    fn stamp(&self, bits: &mut Bits, points: &[Point], room: f64, ring: bool) {
        if points.is_empty() {
            return;
        }
        let (xs, zs) = self.around(points, room);
        for gz in zs.start..zs.end.min(self.cells_z) {
            for gx in xs.start..xs.end.min(self.cells_x) {
                let p = self.middle(gx, gz);
                let near = (ring && crate::terrain::inside(points, p))
                    || points.windows(2).any(|w| to_segment(p, w[0], w[1]) <= room)
                    || (ring && to_segment(p, points[points.len() - 1], points[0]) <= room)
                    || (points.len() == 1 && to_segment(p, points[0], points[0]) <= room);
                if near {
                    bits.set(gz * self.cells_x + gx);
                }
            }
        }
    }

    /// Masks what isn't the ground (see the module's head); `class`: the land use class
    /// of grid cell `k`. Returns the masked cells' count.
    pub fn mask(&mut self, tall: &Tall, class: &dyn Fn(usize) -> u8) -> usize {
        let n = self.cells_x * self.cells_z;
        let (mut high, mut covered) = (Bits::new(n), Bits::new(n));
        for outline in &tall.outlines {
            self.stamp(&mut high, outline, ROOM, true);
        }
        for &(at, radius) in &tall.discs {
            self.stamp(&mut high, &[at], radius + ROOM, false);
        }
        // (Lines a piece at a time: a long road's box is most of the map.)
        for &(line, half) in &tall.hedges {
            for piece in line.windows(2) {
                self.stamp(&mut high, piece, half + ROOM, false);
            }
        }
        for &(line, half) in &tall.roads {
            for piece in line.windows(2) {
                self.stamp(&mut covered, piece, half + ROAD_ROOM, false);
            }
        }
        let woods = |k: usize| matches!(class(k), class::FOREST | class::SCRUB);
        let mut masked = 0;
        for c in 0..self.chunks.len() {
            if self.chunks[c].is_none() {
                continue;
            }
            let (x0, z0) = (
                c % self.chunks_x * CHUNK_CELLS,
                c / self.chunks_x * CHUNK_CELLS,
            );
            for i in 0..CHUNK_CELLS * CHUNK_CELLS {
                let (gx, gz) = (x0 + i % CHUNK_CELLS, z0 + i / CHUNK_CELLS);
                let k = gz * self.cells_x + gx;
                let px = self.chunks[c].as_ref().expect("on the map")[i];
                let shadow = px.flags & SHADED != 0 && {
                    let (gx, gz) = (gx as i64, gz as i64);
                    (gz - SHADOW..=gz + SHADOW).any(|v| {
                        (gx - SHADOW..=gx + SHADOW).any(|u| {
                            (0..self.cells_x as i64).contains(&u)
                                && (0..self.cells_z as i64).contains(&v)
                                && {
                                    let j = v as usize * self.cells_x + u as usize;
                                    high.get(j) || woods(j)
                                }
                        })
                    })
                };
                if high.get(k) || covered.get(k) || shadow {
                    self.chunks[c].as_mut().expect("on the map")[i].flags &= !PHOTO;
                    masked += 1;
                }
            }
        }
        masked
    }

    /// Fills the masked cells from their neighbours of the same `group` (see the module's
    /// head). Returns how many are left without.
    pub fn fill(&mut self, group: &dyn Fn(usize) -> u8) -> usize {
        let mut left: Vec<usize> = (0..self.chunks.len())
            .filter(|&c| self.chunks[c].is_some())
            .flat_map(|c| {
                let (x0, z0) = (
                    c % self.chunks_x * CHUNK_CELLS,
                    c / self.chunks_x * CHUNK_CELLS,
                );
                (0..CHUNK_CELLS * CHUNK_CELLS)
                    .map(move |i| (z0 + i / CHUNK_CELLS, x0 + i % CHUNK_CELLS))
            })
            .map(|(gz, gx)| gz * self.cells_x + gx)
            .filter(|&k| self.px(k).is_some_and(|p| !p.known()))
            .collect();
        for _ in 0..FILL {
            let mut found = Vec::new();
            let mut still = Vec::new();
            for &k in &left {
                let (gx, gz) = (k % self.cells_x, k / self.cells_x);
                let mine = group(k);
                let (mut sum, mut count) = ([0u32; 3], 0u32);
                let around = [
                    (gx > 0).then(|| k - 1),
                    (gx + 1 < self.cells_x).then(|| k + 1),
                    (gz > 0).then(|| k - self.cells_x),
                    (gz + 1 < self.cells_z).then(|| k + self.cells_x),
                ];
                for j in around.into_iter().flatten() {
                    if let Some(p) = self.px(j).filter(|p| p.known() && group(j) == mine) {
                        for i in 0..3 {
                            sum[i] += u32::from(p.rgb[i]);
                        }
                        count += 1;
                    }
                }
                if count > 0 {
                    found.push((k, sum.map(|s| ((s + count / 2) / count) as u8)));
                } else {
                    still.push(k);
                }
            }
            if found.is_empty() {
                break;
            }
            for (k, rgb) in found {
                if let Some(px) = self.px_mut(k) {
                    *px = Px {
                        rgb,
                        flags: px.flags | FILLED,
                    };
                }
            }
            left = still;
        }
        left.len()
    }

    /// The field classes of a farmland polygon's cells (grid indices) by the photo's
    /// strips (`strips.rs`), and how many strips; none where the photo covers too little
    /// of it.
    pub fn strips(&self, cells: &[usize]) -> Option<(Vec<u8>, usize)> {
        let known = cells.iter().filter(|&&k| self.colour(k).is_some()).count();
        if cells.is_empty() || (known as f64) < COVERED * cells.len() as f64 {
            return None;
        }
        let (gx, gz) = (|k: usize| k % self.cells_x, |k: usize| k / self.cells_x);
        let x0 = cells.iter().map(|&k| gx(k)).min()?;
        let z0 = cells.iter().map(|&k| gz(k)).min()?;
        let w = cells.iter().map(|&k| gx(k)).max()? - x0 + 1;
        let h = cells.iter().map(|&k| gz(k)).max()? - z0 + 1;
        let local = |k: usize| (gz(k) - z0) * w + gx(k) - x0;
        let mut field = Field {
            w,
            h,
            inside: vec![false; w * h],
            colour: vec![None; w * h],
        };
        for &k in cells {
            field.inside[local(k)] = true;
            field.colour[local(k)] = self.colour(k).map(|c| c.map(f32::from));
        }
        let (label, strips) = field.split();
        let classes: Vec<u8> = (strips.iter())
            .map(|s| s.colour.map_or(class::STUBBLE, strips::class_of))
            .collect();
        Some((
            cells
                .iter()
                .map(|&k| classes[label[local(k)] as usize])
                .collect(),
            strips.len(),
        ))
    }

    /// The middle and the mean photo's colour of these cells (grid indices), if they're
    /// `least` cells or more, the photo covers most of them and `which` takes the colour.
    pub fn mean(
        &self,
        cells: &[usize],
        (least, which): (usize, fn([f32; 3]) -> bool),
    ) -> Option<(Point, [f32; 3])> {
        let (mut sum, mut at, mut n) = ([0.0f64; 3], (0.0, 0.0), 0usize);
        for &k in cells {
            let p = self.middle(k % self.cells_x, k / self.cells_x);
            at = (at.0 + p.0, at.1 + p.1);
            if let Some(c) = self.colour(k) {
                for i in 0..3 {
                    sum[i] += f64::from(c[i]);
                }
                n += 1;
            }
        }
        if cells.len() < least || (n as f64) < COVERED * cells.len() as f64 {
            return None;
        }
        let colour = sum.map(|s| (s / n as f64) as f32);
        let count = cells.len() as f64;
        which(colour).then_some(((at.0 / count, at.1 / count), colour))
    }

    /// The mean brightness and greenness of the photo per land use class over the map
    /// (`class` of grid cell `k`), where it has any.
    pub fn references(&self, class: &dyn Fn(usize) -> u8) -> Vec<Option<(f32, f32)>> {
        let mut sums = vec![(0.0f64, 0.0f64, 0usize); 256];
        for c in (0..self.chunks.len()).filter(|&c| self.chunks[c].is_some()) {
            let (x0, z0) = (
                c % self.chunks_x * CHUNK_CELLS,
                c / self.chunks_x * CHUNK_CELLS,
            );
            for i in 0..CHUNK_CELLS * CHUNK_CELLS {
                let k = (z0 + i / CHUNK_CELLS) * self.cells_x + x0 + i % CHUNK_CELLS;
                if let Some(rgb) = self.colour(k) {
                    let (lum, green) = looks(rgb);
                    let s = &mut sums[usize::from(class(k))];
                    *s = (
                        s.0 + f64::from(lum).max(1e-4).ln(),
                        s.1 + f64::from(green),
                        s.2 + 1,
                    );
                }
            }
        }
        (sums.into_iter())
            .map(|(l, g, n)| (n > 0).then(|| ((l / n as f64).exp() as f32, (g / n as f64) as f32)))
            .collect()
    }

    /// Grid cell `k`'s tint as a class `class` (see the module's head), none where the
    /// photo has none or the class isn't tinted.
    /// Its colour is the mean over the 3 × 3 cells round it of the same class (`class_at`):
    /// the photo's grain at 2 m was noise, what's 4 m or more across stays.
    pub fn tint(
        &self,
        k: usize,
        class: u8,
        class_at: &dyn Fn(usize) -> u8,
        references: &[Option<(f32, f32)>],
    ) -> Option<[i8; 2]> {
        if matches!(class, class::FOREST | class::WATER | class::PAVED) {
            return None;
        }
        let (lum, green) = references[usize::from(class)]?;
        self.colour(k)?;
        let (gx, gz) = (k % self.cells_x, k / self.cells_x);
        let (mut sum, mut n) = ([0u32; 3], 0u32);
        for v in gz.saturating_sub(1)..=(gz + 1).min(self.cells_z - 1) {
            for u in gx.saturating_sub(1)..=(gx + 1).min(self.cells_x - 1) {
                let j = v * self.cells_x + u;
                if let Some(c) = self.colour(j).filter(|_| class_at(j) == class) {
                    for i in 0..3 {
                        sum[i] += u32::from(c[i]);
                    }
                    n += 1;
                }
            }
        }
        if n == 0 {
            return None;
        }
        let (l, g) = looks(sum.map(|s| ((s + n / 2) / n) as u8));
        let stops = (l.max(1e-4) / lum).log2();
        Some([
            (f64::from(stops) * tint::LIGHT)
                .round()
                .clamp(-127.0, 127.0) as i8,
            (f64::from(g - green) * tint::GREEN)
                .round()
                .clamp(-127.0, 127.0) as i8,
        ])
    }
}

/// For tuning: a picture of `size` cells from grid cell (`x0`, `z0`): the photo as the
/// bake has it (masked cells red, filled ones as filled) on the left, the land use classes
/// in the game's colours on the right. Set `BAKE_FIELDS` to `<out.png>,<x>,<z>,<cells>`
/// (map metres; several `;` apart) to have the bake draw them.
pub fn picture(ground: &Ground, classes: &[u8], spec: &str) -> Result<(), crate::Error> {
    let parts: Vec<&str> = spec.split(',').collect();
    let [out, x, z, size] = parts[..] else {
        return Err("BAKE_FIELDS is <out.png>,<x>,<z>,<cells>".into());
    };
    let (x, z, size): (f64, f64, usize) = (x.parse()?, z.parse()?, size.parse()?);
    let x0 = ((x - ground.lo.0) / CELL).max(0.0) as usize;
    let z0 = ((z - ground.lo.1) / CELL).max(0.0) as usize;
    let width = 2 * size;
    let mut rgb = vec![0u8; width * size * 3];
    for j in 0..size.min(ground.cells_z - z0) {
        for i in 0..size.min(ground.cells_x - x0) {
            let k = (z0 + j) * ground.cells_x + x0 + i;
            let left = match ground.px(k) {
                Some(p) if p.flags & PHOTO != 0 => p.rgb,
                Some(p) if p.known() => p.rgb.map(|v| v / 2 + 64),
                Some(_) => [255, 0, 0],
                None => [0, 0, 0],
            };
            let right = match classes[k] {
                class::FARMLAND => [199, 173, 107],
                class::STUBBLE => [230, 215, 180],
                class::PLOUGHED => [110, 80, 60],
                class::GREEN_CROP => [117, 153, 66],
                class::MEADOW => [60, 150, 60],
                class::FOREST => [30, 70, 30],
                class::PAVED => [80, 80, 80],
                class::RESIDENTIAL => [180, 120, 120],
                _ => [140, 160, 140],
            };
            rgb[(j * width + i) * 3..][..3].copy_from_slice(&left);
            rgb[(j * width + size + i) * 3..][..3].copy_from_slice(&right);
        }
    }
    crate::canopy::png(out, width, size, &rgb)
}
