//! The ground's detail (the graphics setting "Ground detail"): what `shaders/ground.wesl`
//! needs to draw the land by its use (furrows, rows, mown lawns, tussocks, a wood's litter),
//! per vertex of a chunk's ground in place of the land's flat colour. A mesh built for it
//! marks its triangles of land (`FlatMesh::land`), and `Terrain::detail_ground` gives those:
//!
//! - **a UV** of two 16-bit numbers, the same all over a triangle (`Cell::uv`): the land use at
//!   its cell's four corners, the cell's size and which it is, its two ways (`ways`);
//!   `PLAIN` for what isn't land (drives, soil under the crops, the map's edge), drawn as
//!   ever;
//! - **the colour**: red and green the aerial photo's tint (`mesh::tint`), blue the verge
//!   (1 at a road's edge, a half from `VERGE` on) or the bed under water (to 0), alpha a byte
//!   the same all over a triangle: the villages' class, which corners take the second way,
//!   whether it's a bank (`Cell::byte`);
//! - **a normal** smooth over the cells.
//!
//! A corner is the same whichever chunk's cell asks for it (`Corners::at`), so the land goes on
//! across chunks, coarser ones too.

use super::format::class::*;
use super::mesh::{LAND, land_color_class};
use super::ways::{NO_WAY, by_field};
use super::*;
use bevy::platform::collections::HashMap;

/// How far from a road its verge reaches (m).
pub(super) const VERGE: f32 = 4.0;
/// The UV of a triangle that isn't land (no land's: a kind is at most 13).
pub(crate) const PLAIN: [i16; 2] = [i16::MAX, 0];
/// The tint's greenness is this much larger in the colour (`ground.wesl` divides it again).
pub(super) const GREEN_TIMES: f32 = 5.0;
/// Land whose smooth normal's y is below this may be drawn bare (`ground.wesl`): asked
/// whether it's a bank.
const MAYBE_BARE: f32 = 0.95;

/// The land at a cell's corner.
#[derive(Clone, Copy, Default)]
struct Corner {
    normal: Vec3,
    /// Brightness (stops), greenness.
    tint: Vec2,
    /// 1 at a road's edge, 0 from `VERGE` on.
    verge: f32,
    /// The class most of the cells there have (never `PAVED` unless all).
    kind: u8,
    way: u8,
}

/// What a cell's triangles carry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cell {
    /// The class at its corners (a, b, c, d as `cell_triangles`).
    pub kinds: [u8; 4],
    /// Its two ways and which corners take the second (a bit each).
    pub ways: [u8; 2],
    pub second: u8,
    /// Its side in full-detail cells, as a power of 2 (at most 3), and whether its place in
    /// cells of its size is odd along x and z.
    pub size: u8,
    pub odd: [bool; 2],
}

impl Cell {
    /// The cell from its corners' classes and ways: the fields' ways before the others'.
    fn new(corners: [Corner; 4], size: u8, odd: [bool; 2]) -> Self {
        let kinds = corners.map(|c| c.kind);
        let field = |c: &&Corner| by_field(c.kind);
        let mut ways = (corners.iter().filter(field))
            .chain(corners.iter().filter(|c| !field(c)))
            .map(|c| c.way)
            .filter(|&way| way != NO_WAY);
        let first = ways.next().unwrap_or(0);
        let other = ways.find(|&way| way != first);
        let second = (corners.iter().enumerate())
            .filter(|(_, c)| Some(c.way) == other)
            .fold(0, |bits, (k, _)| bits | 1 << k);
        Self {
            kinds,
            ways: [first, other.unwrap_or(0)],
            second,
            size,
            odd,
        }
    }

    /// As the shader unpacks it (`cell_of` in `ground.wesl`). Neither number is ever 65535,
    /// which a snorm can't hold.
    pub(crate) fn uv(self) -> [i16; 2] {
        let kinds =
            (self.kinds.iter().enumerate()).fold(0, |n, (k, &c)| n | u16::from(c) << (4 * k));
        let about = u16::from(self.size)
            | u16::from(self.odd[0]) << 2
            | u16::from(self.odd[1]) << 3
            | u16::from(self.ways[0]) << 4
            | u16::from(self.ways[1]) << 10;
        [kinds, about].map(|n| (i32::from(n) - 32767) as i16)
    }

    /// The colour's alpha: the villages' class `code`, the corners on the second way, a bank.
    fn byte(self, code: u8, bank: bool) -> f32 {
        f32::from(code | self.second << 3 | u8::from(bank) << 7) / 255.0
    }
}

/// A chunk's corners, and what's needed to find them.
struct Corners<'a> {
    terrain: &'a Terrain,
    chunk: &'a Chunk,
    crops: bool,
    /// The chunk's corner in full-detail cells.
    lo: (usize, usize),
    /// All that has a verge in the chunk.
    verges: Vec<Verge>,
    /// The chunk's own cells and its heights at its vertices, in rows.
    cells: Vec<Land>,
    heights: Vec<f32>,
}

/// A cell's land: its class as drawn, its way, the photo's tint where it's drawn as its own.
#[derive(Clone, Copy, PartialEq)]
struct Land {
    class: u8,
    way: u8,
    tint: Vec2,
}

/// What has a verge: a road's segment or a junction (as the road grid counts them), and the box
/// its verge lies in.
struct Verge {
    road: usize,
    segment: usize,
    lo: Vec2,
    hi: Vec2,
}

impl Land {
    /// Off the map, or paved.
    const NONE: Self = Self {
        class: PAVED,
        way: NO_WAY,
        tint: Vec2::ZERO,
    };

    /// `chunk`'s cell `k`, `ways` the chunk's.
    fn of(chunk: &Chunk, ways: &[u8], k: usize, crops: bool) -> Self {
        let class = chunk.classes[k];
        let drawn = land_color_class(class, crops);
        let photo = (chunk.tint.get(k)).filter(|_| drawn == class);
        Self {
            class: drawn,
            way: ways.get(k).copied().unwrap_or(NO_WAY),
            tint: photo.map_or(Vec2::ZERO, |&photo| super::mesh::tint(photo).into()),
        }
    }
}

impl<'a> Corners<'a> {
    fn new(terrain: &'a Terrain, chunk: &'a Chunk, crops: bool) -> Self {
        let (n, s) = (terrain.chunk_cells, chunk.step);
        let (lo, hi) = terrain.chunk_bounds(chunk.index);
        let ways = terrain.ways(chunk);
        let side = n / s + 1;
        Self {
            terrain,
            chunk,
            crops,
            lo: terrain.chunk_corner(chunk),
            verges: terrain.verges(lo, hi),
            cells: (0..chunk.classes.len())
                .map(|k| Land::of(chunk, ways, k, crops))
                .collect(),
            heights: (0..side * side)
                .map(|k| chunk.height(k % side * s, k / side * s, n))
                .collect(),
        }
    }

    /// The chunk of the full-detail cell (`x`, `z`), if on the map (one that isn't here is
    /// noted, `watch_missing`).
    fn chunk_of(&self, x: usize, z: usize) -> Option<&Chunk> {
        let t = self.terrain;
        let n = t.chunk_cells;
        if x.wrapping_sub(self.lo.0) < n && z.wrapping_sub(self.lo.1) < n {
            return Some(self.chunk);
        }
        if x >= t.cells_x || z >= t.cells_z {
            return None;
        }
        let index = z / n * t.chunks_x() + x / n;
        if !t.layout.has_index(index) {
            return None;
        }
        let chunk = t.chunk(index);
        if chunk.is_none() {
            note_missing();
        }
        chunk
    }

    /// The land at the full-detail vertex (`x`, `z`): on a side shared with a coarser chunk
    /// what that draws there, between its own corners.
    fn at(&self, x: usize, z: usize) -> Corner {
        let t = self.terrain;
        let n = t.chunk_cells;
        let around = [(1, 1), (0, 1), (1, 0), (0, 0)];
        let mut s = self.chunk.step;
        if x.is_multiple_of(n) || z.is_multiple_of(n) {
            // (A cell at -1 wraps past the map.)
            for (i, j) in around {
                let chunk = self.chunk_of(x.wrapping_sub(i), z.wrapping_sub(j));
                s = s.max(chunk.map_or(1, |c| c.step));
            }
        }
        let (dx, dz) = (x % s, z % s);
        if dx + dz > 0 {
            let (a, b, share) = if dx > 0 {
                ((x - dx, z), (x - dx + s, z), dx)
            } else {
                ((x, z - dz), (x, z - dz + s), dz)
            };
            let share = share as f32 / s as f32;
            let (a, b) = (self.at(a.0, a.1), self.at(b.0, b.1));
            let near = if share < 0.5 { a } else { b };
            return Corner {
                normal: a.normal.lerp(b.normal, share),
                tint: a.tint.lerp(b.tint, share),
                verge: a.verge + (b.verge - a.verge) * share,
                ..near
            };
        }
        let inside = |v: usize, lo: usize| v > lo && v < lo + n;
        let own = inside(x, self.lo.0) && inside(z, self.lo.1);
        let height = |x: usize, z: usize| {
            if own {
                // (Its own chunk's: `x` and `z` are at most a cell of its beyond the corner.)
                self.heights[(z - self.lo.1) / s * (n / s + 1) + (x - self.lo.0) / s]
            } else {
                t.vertex(x, z).y
            }
        };
        let slope = |lo: f32, hi: f32, cells: usize| (hi - lo) / (cells.max(1) as f32 * t.cell);
        let (x0, x1) = (x.saturating_sub(s), (x + s).min(t.cells_x));
        let (z0, z1) = (z.saturating_sub(s), (z + s).min(t.cells_z));
        let normal = Vec3::new(
            -slope(height(x0, z), height(x1, z), x1 - x0),
            1.0,
            -slope(height(x, z0), height(x, z1), z1 - z0),
        )
        .normalize();
        // The four cells' classes as drawn, tints and ways.
        let mut cells = [Land::NONE; 4];
        let mut count = 0.0;
        for (cell, (i, j)) in cells.iter_mut().zip(around) {
            let (x, z) = (x.wrapping_sub(i), z.wrapping_sub(j));
            if own {
                let (x, z) = ((x - self.lo.0) / s, (z - self.lo.1) / s);
                *cell = self.cells[z * (n / s) + x];
            } else if let Some(chunk) = self.chunk_of(x, z) {
                let k = z % n / chunk.step * (n / chunk.step) + x % n / chunk.step;
                *cell = Land::of(chunk, t.ways(chunk), k, self.crops);
            } else {
                continue;
            }
            count += 1.0;
        }
        let tint = cells.iter().map(|c| c.tint).sum::<Vec2>() / f32::max(count, 1.0);
        let alike = |c: &Land| (c.class, c.way) == (cells[0].class, cells[0].way);
        let (kind, way) = if cells.iter().all(alike) {
            (cells[0].class, cells[0].way)
        } else {
            // One of the commonest by chance, so a border isn't pulled one way.
            let first = (hash((x * 73 + z * 9151) as u32) * 4.0) as usize;
            let many = |class: u8| cells.iter().filter(|c| c.class == class).count();
            let kind = (0..4)
                .map(|k| cells[(k + first) % 4].class)
                .filter(|&class| class != PAVED)
                .max_by_key(|&class| many(class))
                .unwrap_or(PAVED);
            let way = (0..4)
                .map(|k| cells[(k + first) % 4])
                .find(|c| c.way != NO_WAY && (c.class == kind || !by_field(kind)))
                .map_or(NO_WAY, |c| c.way);
            (kind, way)
        };
        let at = Vec2::new(x as f32, z as f32) * t.cell + t.layout.lo;
        Corner {
            normal,
            tint,
            verge: self.verge(at),
            kind,
            way,
        }
    }

    /// How near `p` is to a road for cars or a junction (`Terrain::car_road_clearance`, but
    /// asked of the chunk's own list).
    fn verge(&self, p: Vec2) -> f32 {
        let there = |v: &&Verge| p.cmpge(v.lo).all() && p.cmple(v.hi).all();
        let away = (self.verges.iter().filter(there))
            .map(|v| self.terrain.clearance_of(v.road, v.segment, p))
            .fold(VERGE, f32::min);
        1.0 - away / VERGE
    }
}

impl Terrain {
    /// What has a verge that reaches into the box from `lo` to `hi`.
    fn verges(&self, lo: Vec2, hi: Vec2) -> Vec<Verge> {
        let (near_lo, near_hi) = (lo - VERGE, hi + VERGE);
        let mut near: Vec<(usize, usize)> = (self.road_grid.in_box(near_lo, near_hi))
            // (A junction once, whatever its segment.)
            .map(|(r, i)| (r as usize, i as usize))
            .map(|(r, i)| (r, if r < self.roads.len() { i } else { 0 }))
            .collect();
        near.sort_unstable();
        near.dedup();
        let verge = |(r, i): (usize, usize)| {
            let round = |points: &mut dyn Iterator<Item = Vec2>, reach: f32| {
                let none = (Vec2::INFINITY, Vec2::NEG_INFINITY);
                let (a, b) = points.fold(none, |(a, b), p| (a.min(p), b.max(p)));
                Verge {
                    road: r,
                    segment: i,
                    lo: a - reach,
                    hi: b + reach,
                }
            };
            match self.roads.get(r) {
                Some(road) if road.bridge || !road.for_cars() => None,
                Some(road) => {
                    let mut ends = [road.points[i], road.points[i + 1]].into_iter();
                    Some(round(&mut ends, road.half_width_most() + VERGE))
                }
                None => {
                    let corner = self.corners.get(r - self.roads.len())?;
                    Some(round(&mut corner.points.iter().map(|q| q.xz()), VERGE))
                }
            }
        };
        (near.into_iter().filter_map(verge))
            .filter(|v| v.lo.cmple(hi).all() && v.hi.cmpge(lo).all())
            .collect()
    }

    /// Whether any water reaches into the box from `lo` to `hi`: without, no bed and no bank.
    fn wet_box(&self, lo: Vec2, hi: Vec2) -> bool {
        let lake = |x: f32, z: f32| {
            let index = self.chunk_at(Vec2::new(x, z));
            self.lakes.get(index).is_some_and(|lake| lake.is_some())
        };
        lake(lo.x, lo.y)
            || lake(hi.x, lo.y)
            || lake(lo.x, hi.y)
            || lake(hi.x, hi.y)
            || (self.road_grid.in_box(lo, hi)).any(|(r, _)| {
                (self.roads.get(r as usize)).is_some_and(|road| road.kind == RoadKind::Water)
            })
    }

    /// Chunk `index`'s ground (`mesh`, its land marked: `FlatMesh::land`; with `crops` drawn)
    /// changed for the detail as the module's head says, and its UVs.
    pub fn detail_ground(&self, index: usize, crops: bool, mesh: &mut FlatMesh) -> Vec<[i16; 2]> {
        let _span = crate::profile_span!("chunk ground's detail");
        let mut uvs = vec![PLAIN; mesh.positions.len()];
        let Some(chunk) = self.chunk_here(index).filter(|c| c.step <= 8) else {
            // (Nothing marked: a chunk that isn't here has no ground.)
            for color in &mut mesh.colors {
                color[3] = unmarked(color[3]);
            }
            return uvs;
        };
        let (s, m) = (chunk.step, self.chunk_cells / chunk.step);
        let size = s as f32 * self.cell;
        let (lo, hi) = self.chunk_bounds(index);
        let corners = Corners::new(self, chunk, crops);
        let (x0, z0) = corners.lo;
        let grid: Vec<Corner> = (0..(m + 1) * (m + 1))
            .map(|k| corners.at(x0 + k % (m + 1) * s, z0 + k / (m + 1) * s))
            .collect();
        let wet = self.wet_box(lo, hi);
        // What's asked at a vertex, once for all the triangles that meet there: its verge
        // (`None` at a corner of the grid) and the water's level.
        let mut asked: HashMap<[u32; 2], (Option<f32>, Option<f32>)> = HashMap::default();
        // The last triangle's cell: its corners as drawn, and packed.
        let mut last = None;
        for t in 0..mesh.triangles() {
            let range = 3 * t..3 * t + 3;
            if mesh.colors[range.clone()].iter().any(|c| c[3] < LAND) {
                for color in &mut mesh.colors[range] {
                    color[3] = unmarked(color[3]);
                }
                continue;
            }
            let v = [0, 1, 2].map(|k| Vec3::from_array(mesh.positions[3 * t + k]));
            let centre = ((v[0] + v[1] + v[2]).xz() / 3.0 - lo) / size;
            let cell = |v: f32| (v.max(0.0) as usize).min(m - 1);
            let (jx, jz) = (cell(centre.x), cell(centre.y));
            let (four, packed) = match last {
                Some((of, four, packed)) if of == (jx, jz) => (four, packed),
                _ => {
                    let k = jz * (m + 1) + jx;
                    let mut four = [grid[k], grid[k + 1], grid[k + m + 1], grid[k + m + 2]];
                    if corners.cells[jz * m + jx].class == PAVED {
                        // Paved ground keeps to its cells.
                        four = four.map(|c| Corner { kind: PAVED, ..c });
                    }
                    let odd = [x0 / s + jx, z0 / s + jz].map(|v| v % 2 == 1);
                    let packed = Cell::new(four, s.ilog2() as u8, odd);
                    last = Some(((jx, jz), four, packed));
                    (four, packed)
                }
            };
            let geometric = Vec3::from_array(mesh.normals[3 * t]);
            let mut lowest: f32 = 1.0;
            let mut bed: f32 = 0.0;
            let mut blue = [0.0; 3];
            for k in 0..3 {
                let f = (v[k].xz() - lo) / size - Vec2::new(jx as f32, jz as f32);
                let f = f.clamp(Vec2::ZERO, Vec2::ONE);
                let at_corner = (f - f.round()).abs().max_element() < 1e-3;
                let Corner {
                    normal,
                    tint,
                    mut verge,
                    ..
                } = if at_corner {
                    four[(f.y.round() * 2.0 + f.x.round()) as usize]
                } else {
                    let mix = |a: Corner, b: Corner, t: f32| Corner {
                        normal: a.normal.lerp(b.normal, t),
                        tint: a.tint.lerp(b.tint, t),
                        verge: a.verge + (b.verge - a.verge) * t,
                        ..a
                    };
                    mix(mix(four[0], four[1], f.x), mix(four[2], four[3], f.x), f.y)
                };
                let mut level = None;
                if wet || !at_corner {
                    // (On a road's cut its own distance.)
                    let p = v[k].xz();
                    let own = *(asked.entry(p.to_array().map(f32::to_bits))).or_insert_with(|| {
                        let verge = (!at_corner).then(|| corners.verge(p));
                        (verge, if wet { self.level(p) } else { None })
                    });
                    verge = own.0.unwrap_or(verge);
                    level = own.1;
                }
                // Steep beside a road's cut the triangles as they are.
                // (Between two corners of a coarser side a corner's isn't a unit either.)
                let mut normal = normal.normalize();
                let apart = ((0.93 - normal.dot(geometric)) / 0.1).clamp(0.0, 1.0);
                if apart > 0.0 {
                    normal = normal.lerp(geometric, apart).normalize();
                }
                lowest = lowest.min(normal.y);
                let under = level.map_or(0.0, |level| water::bed_under(level, v[k].y));
                bed = bed.max(under);
                blue[k] = 0.5 + 0.5 * if under > 0.0 { -under } else { verge };
                mesh.normals[3 * t + k] = normal.to_array();
                mesh.colors[3 * t + k][..2]
                    .copy_from_slice(&[0.5 + tint.x, 0.5 + GREEN_TIMES * tint.y]);
            }
            let bank = wet && lowest < MAYBE_BARE && self.bank_up(v, 0.0) > 0.0;
            for k in 0..3 {
                let color = &mut mesh.colors[3 * t + k];
                // (Under water no class of the villages' ground, as `wet_ground`.)
                let code = if bed > 0.0 { 0 } else { code(color[3]) };
                (color[2], color[3]) = (blue[k], packed.byte(code, bank));
                uvs[3 * t + k] = packed.uv();
            }
        }
        uvs
    }
}

/// A colour's alpha without the mark of land (`FlatMesh::land`).
fn unmarked(alpha: f32) -> f32 {
    if alpha >= LAND { alpha - LAND } else { alpha }
}

/// The villages' class of marked land (`mesh::village_alpha`: 1 is none).
fn code(alpha: f32) -> u8 {
    match (unmarked(alpha) * 255.0).round() as u8 {
        u8::MAX => 0,
        code => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::format::village;
    use crate::terrain::ways::WAYS;

    const SHADER: &str = include_str!("../shaders/ground.wesl");

    /// The numbers in `text` (the shader's) from `after` to the next `;`.
    fn numbers_of(text: &str, after: &str) -> Vec<f32> {
        let from = text.find(after).unwrap_or_else(|| panic!("no {after}")) + after.len();
        let to = from + text[from..].find(';').unwrap();
        (text[from..to].split(|c: char| !(c.is_ascii_digit() || c == '.')))
            .filter_map(|v| v.parse().ok())
            .collect()
    }

    fn numbers(after: &str) -> Vec<f32> {
        numbers_of(SHADER, after)
    }

    /// The shader's constants and land colours are the code's.
    #[test]
    fn the_shaders_numbers_are_the_codes() {
        assert_eq!(numbers("const WAYS: f32 ="), [f32::from(WAYS)]);
        assert_eq!(numbers("const VERGE: f32 ="), [VERGE]);
        assert_eq!(numbers("const GREEN_TIMES: f32 ="), [GREEN_TIMES]);
        let rgb = |c: Vec3| c.to_array().to_vec();
        assert_eq!(numbers("const BED: vec3<f32> = vec3("), rgb(water::BED));
        // (`ground_color` has a grey jitter: the same added to all.)
        let near = |a: &[f32], class: u8, up: f32| {
            let b = ground_color(class, up, 0);
            let off = b[0] - a[0];
            let same = (0..3).all(|k| (b[k] - a[k] - off).abs() < 1e-5);
            assert!(same && off.abs() <= 0.0201, "class {class}: {a:?} {b:?}");
        };
        near(&numbers("const EARTH: vec3<f32> = vec3("), MEADOW, 0.5);
        let colours = SHADER.split("fn land_base").nth(1).unwrap();
        for class in 0..=CEMETERY {
            let case = format!("case {class}u: {{ return vec3(");
            let case = match colours.contains(&case) {
                true => case,
                false => "default: { return vec3(".into(),
            };
            // (Water is drawn as grass.)
            if class != WATER {
                near(&numbers_of(colours, &case), class, 1.0);
            }
        }
    }

    /// What a vertex carries reads back as the shader reads it, from the 16-bit snorms and the
    /// alpha's byte.
    #[test]
    fn what_a_vertex_carries_reads_back() {
        let read = |uv: [i16; 2]| {
            uv.map(|v| (((f32::from(v) / 32767.0).max(-1.0) * 32767.0).round() + 32767.0) as u32)
        };
        assert!(f32::from(PLAIN[0]) / 32767.0 >= 0.99995);
        let mut checked = 0;
        for n in 0..4000u32 {
            let some = |k: u32, below: u8| (hash(n * 16 + k) * f32::from(below)) as u8;
            let kinds = [0, 1, 2, 3].map(|k| some(k, 14));
            let (a, b) = (some(4, WAYS), some(5, WAYS));
            let ways = [a, if a == b { 0 } else { b }];
            let cell = Cell {
                kinds,
                ways,
                second: some(6, 16),
                size: some(7, 4),
                odd: [some(8, 2) == 1, some(9, 2) == 1],
            };
            let uv = cell.uv();
            assert!(f32::from(uv[0]) / 32767.0 < 0.99995, "{cell:?}");
            let [x, y] = read(uv);
            assert_eq!([0, 4, 8, 12].map(|k| (x >> k & 15) as u8), kinds);
            let back = (y & 3, y >> 2 & 1 == 1, y >> 3 & 1 == 1);
            assert_eq!(back, (u32::from(cell.size), cell.odd[0], cell.odd[1]));
            assert_eq!([y >> 4 & 63, y >> 10 & 63].map(|v| v as u8), ways);
            let (code, bank) = (some(10, village::COUNT), some(11, 2) == 1);
            let byte = (cell.byte(code, bank) * 255.0).round() as u8;
            assert_eq!((byte & 7, byte >> 7 == 1), (code, bank));
            assert_eq!(byte >> 3 & 15, cell.second);
            checked += 1;
        }
        assert_eq!(checked, 4000);
    }

    /// The land is the same at a corner whichever of the chunks round it asks, beside coarser
    /// chunks too: no seam.
    #[test]
    fn a_corner_is_the_same_from_every_chunk_round_it() {
        let (terrain, _) = crate::terrain::stream::tests::gerach();
        let corners = |index: usize| {
            let chunk = terrain.chunk_here(index)?;
            Some(Corners::new(terrain, chunk, true))
        };
        let (n, w) = (terrain.chunk_cells, terrain.chunks_x());
        let (mut like, mut unlike) = (0, 0);
        for index in (0..terrain.chunk_count())
            .filter(|i| i % w + 1 < w)
            .step_by(3)
        {
            for (other, along_z) in [(index + 1, true), (index + w, false)] {
                let Some(a) = corners(index) else { continue };
                let Some(b) = (other < terrain.chunk_count())
                    .then(|| corners(other))
                    .flatten()
                else {
                    continue;
                };
                if a.chunk.step == b.chunk.step {
                    like += 1;
                    if like % 20 != 0 {
                        continue;
                    }
                } else {
                    unlike += 1;
                }
                for k in 0..=n {
                    let (x, z) = if along_z {
                        (b.lo.0, b.lo.1 + k)
                    } else {
                        (b.lo.0 + k, b.lo.1)
                    };
                    let (p, q) = (a.at(x, z), b.at(x, z));
                    assert_eq!((p.kind, p.way), (q.kind, q.way), "({x}, {z})");
                    assert!(p.normal.distance(q.normal) < 1e-6 && p.tint == q.tint);
                    assert_eq!(p.verge, q.verge);
                }
                // The coarser side's own triangles run straight between its corners.
                let coarse = a.chunk.step.max(b.chunk.step);
                for k in (0..n).filter(|k| k % coarse != 0) {
                    let at = |k: usize| {
                        if along_z {
                            a.at(b.lo.0, b.lo.1 + k)
                        } else {
                            a.at(b.lo.0 + k, b.lo.1)
                        }
                    };
                    let (from, to) = (k / coarse * coarse, k / coarse * coarse + coarse);
                    let share = (k - from) as f32 / coarse as f32;
                    let straight = at(from).normal.lerp(at(to).normal, share);
                    assert!(at(k).normal.distance(straight) < 1e-6);
                }
            }
        }
        println!("{like} borders of one step, {unlike} of two");
        assert!(unlike > 200, "{unlike}");
    }

    /// Only the triangles of land change: drives, lots, pitches, the soil under the crops and
    /// the map's edge are drawn as ever (`PLAIN`), every triangle where it was; paved cells
    /// have no other land at any corner (no grass on asphalt), and the villages' classes stay.
    #[test]
    fn only_the_land_is_drawn_in_detail() {
        let (terrain, _) = crate::terrain::stream::tests::gerach();
        let ribbons = RoadRibbons::new(terrain);
        let (mut land, mut plain, mut paved, mut villages) = (0, 0, 0, 0);
        for index in (0..terrain.chunk_count()).step_by(61) {
            let mut before = FlatMesh::default();
            ribbons.ground_mesh(terrain, index, true, &mut before);
            let mut marked = FlatMesh {
                marks_land: true,
                ..default()
            };
            ribbons.ground_mesh(terrain, index, true, &mut marked);
            for mesh in [&mut before, &mut marked] {
                terrain.wet_ground(mesh);
                terrain.edge_skirt(index, mesh);
                mesh.take_paved(&mut FlatMesh::default());
            }
            let marks: Vec<bool> = marked.colors.iter().map(|c| c[3] >= LAND).collect();
            let uvs = terrain.detail_ground(index, true, &mut marked);
            assert_eq!(uvs.len(), marked.positions.len());
            assert!(before.positions == marked.positions, "chunk {index}");
            for t in 0..before.triangles() {
                let k = 3 * t;
                assert!(uvs[k..k + 3].iter().all(|uv| *uv == uvs[k]));
                if !marks[k] {
                    assert_eq!(uvs[k], PLAIN);
                    assert_eq!(before.colors[k..k + 3], marked.colors[k..k + 3]);
                    assert_eq!(before.normals[k..k + 3], marked.normals[k..k + 3]);
                    plain += 1;
                    continue;
                }
                land += 1;
                assert_ne!(uvs[k], PLAIN);
                let byte = marked.colors[k..k + 3].iter().map(|c| c[3]);
                assert!(byte.clone().all(|a| a == marked.colors[k][3]));
                assert!(
                    marked.colors[k..k + 3]
                        .iter()
                        .flatten()
                        .all(|v| (0.0..=1.0).contains(v))
                );
                let kinds = (i32::from(uvs[k][0]) + 32767) as u16;
                let centre = (0..3)
                    .map(|j| Vec3::from_array(marked.positions[k + j]))
                    .sum::<Vec3>();
                let class = terrain.cell_class(centre.x / 3.0, centre.z / 3.0);
                let corners = [0, 4, 8, 12].map(|k| (kinds >> k & 15) as u8);
                if class == PAVED {
                    assert_eq!(corners, [PAVED; 4]);
                    paved += 1;
                } else {
                    assert!(!corners.contains(&PAVED), "chunk {index}: {corners:?}");
                }
                // (Under water it has none.)
                let had = before.colors[k..k + 3]
                    .iter()
                    .all(|c| c[3] == before.colors[k][3]);
                if had && terrain.bed(centre / 3.0).is_none() {
                    let a = code(before.colors[k][3]);
                    let b = (marked.colors[k][3] * 255.0).round() as u8 & 7;
                    if b != 0 {
                        assert_eq!(a, b);
                        villages += 1;
                    }
                }
            }
        }
        println!("{land} triangles of land, {plain} others, {paved} paved, {villages} in villages");
        assert!(land > 100_000 && plain > 1000 && paved > 100 && villages > 1000);
    }

    /// The verge from the chunk's own list is the road grid's (`Terrain::car_road_clearance`), and
    /// where no water reaches a chunk (`Terrain::wet_box`) there is none.
    #[test]
    fn a_chunks_verges_and_water_are_the_maps() {
        let (terrain, _) = crate::terrain::stream::tests::gerach();
        let (mut verges, mut beyond, mut dry) = (0, 0, 0);
        for index in (0..terrain.chunk_count()).step_by(41) {
            let Some(chunk) = terrain.chunk_here(index) else {
                continue;
            };
            let (lo, hi) = terrain.chunk_bounds(index);
            let corners = Corners::new(terrain, chunk, true);
            let wet = terrain.wet_box(lo, hi);
            dry += u32::from(!wet);
            for k in 0..400u32 {
                let at = Vec2::new(hash(k * 2 + 7), hash(k * 2 + 8));
                let p = lo + (hi - lo) * at;
                let there = 1.0 - terrain.car_road_clearance(p, VERGE) / VERGE;
                assert_eq!(corners.verge(p), there, "{p}");
                verges += u32::from(there > 0.0);
                beyond += u32::from(there == 0.0);
                if !wet {
                    assert_eq!(terrain.level(p), None, "{p}");
                    let tri = [p.extend(0.0).xzy(); 3];
                    assert_eq!(terrain.bank_up(tri, 0.0), 0.0, "{p}");
                }
            }
        }
        println!("{verges} on verges, {beyond} beyond, {dry} dry chunks");
        assert!(verges > 500 && beyond > 5000 && dry > 50);
    }
}
