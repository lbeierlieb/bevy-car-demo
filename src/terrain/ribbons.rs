//! The roads as drawn: the grid of road segments near each cell (`RoadGrid`), the ribbons
//! along the roads per chunk (`RoadRibbons`), a ribbon's segment and its outline
//! (`Strip`), and the clipping that leaves only the best road drawn where roads overlap
//! (`Terrain::covered_in`, `uncovered`).

use super::*;
use std::ops::Range;

/// The road segments (road, segment start) whose ribbons reach into each cell of a grid
/// over the map, and the corners ((road count + corner, 0)), in the order of the roads
/// and their segments. Kept in blocks of a chunk each, only for the chunks on the map: a
/// cell elsewhere has none. A cell's entries are runs of one road's segments one after
/// another (a road's ribbon crosses a cell in about ten), so it holds its runs, in
/// compressed rows.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct RoadGrid {
    lo: Vec2,
    /// A cell's side (m): `ROAD_CELL`, or a little more so a chunk is a whole number of
    /// them.
    cell: f32,
    /// Cells along x and z of the whole rectangle, and along a block's side.
    cells_x: usize,
    cells_z: usize,
    per_block: usize,
    /// Blocks (chunks) along x, and per block its part and place in it (`PART_SHIFT`;
    /// `u32::MAX`: none, `BLOCK_NOT_HERE`: on the map but not here, a streamed map's).
    blocks_x: usize,
    blocks: Vec<u32>,
    /// The blocks' cells' runs: the whole map's in one, a streamed map's a part per group
    /// (each shared with its group, so putting the groups' together copies none).
    parts: Vec<std::sync::Arc<Part>>,
}

/// Some blocks' cells' runs, and where each cell's start (block by block).
#[derive(Clone, PartialEq, Debug, Default)]
pub(super) struct Part {
    starts: Starts,
    runs: Vec<Run>,
}

/// A block's place in `RoadGrid::blocks`: its part's number shifted up by this, its place
/// among the part's blocks below.
const PART_SHIFT: u32 = 20;

/// One road's segments `first`, `first` + 1 … (`count` of them) in a cell.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Run {
    road: u32,
    first: u32,
    count: u32,
}

/// Where each kept cell's runs start: per block where its cells' start (`u32`) and per
/// cell an offset from there (`u16`, and one more per block: where its last cell's end),
/// unless a block has more runs than that reaches.
#[derive(Clone, PartialEq, Debug)]
enum Starts {
    Blocks { blocks: Vec<u32>, cells: Vec<u16> },
    Cells(Vec<u32>),
}

impl Default for Starts {
    fn default() -> Self {
        Self::Cells(vec![0])
    }
}

impl Part {
    /// The part of runs `runs`, each of `kept` blocks' cells (`cells_per_block` a block)
    /// starting at `starts` (one more at the end).
    fn new(starts: Vec<u32>, runs: Vec<Run>, kept: usize, cells_per_block: usize) -> Self {
        // Offsets within a block, if every block's runs are few enough.
        let short = (0..kept).all(|k| {
            starts[(k + 1) * cells_per_block] - starts[k * cells_per_block] <= u32::from(u16::MAX)
        });
        let starts = if short {
            let block_starts: Vec<u32> = (0..kept).map(|k| starts[k * cells_per_block]).collect();
            let cells = (0..kept * (cells_per_block + 1))
                .map(|c| {
                    let (k, local) = (c / (cells_per_block + 1), c % (cells_per_block + 1));
                    (starts[k * cells_per_block + local] - block_starts[k]) as u16
                })
                .collect();
            Starts::Blocks {
                blocks: block_starts,
                cells,
            }
        } else {
            Starts::Cells(starts)
        };
        Self { starts, runs }
    }

    /// Where the runs of cell `local` of its block `slot` start and end in `runs`.
    #[inline]
    fn range(&self, slot: usize, local: usize, per: usize) -> std::ops::Range<usize> {
        match &self.starts {
            Starts::Cells(starts) => {
                let k = slot * per + local;
                starts[k] as usize..starts[k + 1] as usize
            }
            Starts::Blocks { blocks, cells } => {
                let (base, k) = (blocks[slot] as usize, slot * (per + 1) + local);
                base + usize::from(cells[k])..base + usize::from(cells[k + 1])
            }
        }
    }

    #[cfg(test)]
    fn memory(&self) -> usize {
        let starts = match &self.starts {
            Starts::Cells(starts) => starts.capacity() * 4,
            Starts::Blocks { blocks, cells } => blocks.capacity() * 4 + cells.capacity() * 2,
        };
        starts + self.runs.capacity() * size_of::<Run>()
    }
}

/// Some blocks of a road grid (a streamed map's group's chunks'), to put together with
/// others' (`RoadGrid::assemble`).
#[derive(Clone, Default)]
pub(super) struct Blocks {
    /// The blocks (chunks), ascending, and their cells' runs.
    blocks: Vec<u32>,
    part: std::sync::Arc<Part>,
}

impl Blocks {
    /// The blocks of the chunks on the map `here` says are, from the roads and corners
    /// `road_ids` and `corner_ids` name (as `RoadGrid::of`).
    pub(super) fn of(
        roads: &[Road],
        road_ids: Option<&[u32]>,
        corners: &[Corner],
        corner_ids: Option<&[u32]>,
        layout: &Layout,
        here: impl Fn(usize) -> bool,
    ) -> Self {
        let mut grid = RoadGrid::shell(layout);
        let mut kept = 0;
        let mut held = Vec::new();
        for (i, slot) in grid.blocks.iter_mut().enumerate() {
            if *slot != u32::MAX && here(i) {
                *slot = kept;
                kept += 1;
                held.push(i as u32);
            }
        }
        let per_block = grid.per_block;
        // Every entry with the cells it covers, in order.
        let mut entries: Vec<((u32, u32), [u32; 4])> = Vec::new();
        let cells = |grid: &RoadGrid, lo: Vec2, hi: Vec2| {
            let ((x0, z0), (x1, z1)) = (grid.cell(lo), grid.cell(hi));
            [x0, z0, x1, z1].map(|c| c as u32)
        };
        let all_roads: Vec<u32>;
        let road_ids = match road_ids {
            Some(ids) => ids,
            None => {
                all_roads = (0..roads.len() as u32).collect();
                &all_roads
            }
        };
        for (r, road) in road_ids
            .iter()
            .filter_map(|&r| Some((r, roads.get(r as usize)?)))
        {
            for (i, pair) in road.points.windows(2).enumerate() {
                // A waterway as far as its bed reaches (`Terrain::water`) and its banks
                // (`Terrain::bank_up`).
                let reach = if road.kind == RoadKind::Water {
                    let banks = water::reach(road.width) + water::BANKS;
                    Vec2::splat(banks.max(road.widest() / 2.0 + JOIN_REACH))
                } else {
                    Vec2::splat(road.widest() / 2.0 + JOIN_REACH)
                };
                let (lo, hi) = (pair[0].min(pair[1]) - reach, pair[0].max(pair[1]) + reach);
                entries.push(((r, i as u32), cells(&grid, lo, hi)));
            }
        }
        let all_corners: Vec<u32>;
        let corner_ids = match corner_ids {
            Some(ids) => ids,
            None => {
                all_corners = (0..corners.len() as u32).collect();
                &all_corners
            }
        };
        for (c, corner) in corner_ids
            .iter()
            .filter_map(|&c| Some((c, corners.get(c as usize)?)))
        {
            let (lo, hi) = corner
                .points
                .iter()
                .fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
                    (lo.min(p.xz()), hi.max(p.xz()))
                });
            entries.push(((roads.len() as u32 + c, 0), cells(&grid, lo, hi)));
        }
        // The entries reaching into each kept block (in order), then block by block each
        // cell's runs: no list per cell of the whole map at once.
        let b = per_block;
        let mut counts = vec![0u32; kept as usize + 1];
        for &(_, span) in &entries {
            grid.each_block(span, |s| counts[s + 1] += 1);
        }
        for k in 1..counts.len() {
            counts[k] += counts[k - 1];
        }
        let mut by_block = vec![0u32; counts[kept as usize] as usize];
        let mut next = counts.clone();
        for (e, &(_, span)) in entries.iter().enumerate() {
            grid.each_block(span, |s| {
                by_block[next[s] as usize] = e as u32;
                next[s] += 1;
            });
        }
        drop(next);
        let blocks_x = grid.blocks_x;
        let mut cells: Vec<Vec<Run>> = vec![Vec::new(); b * b];
        let mut starts = Vec::with_capacity(kept as usize * b * b + 1);
        starts.push(0u32);
        let mut runs = Vec::new();
        for &block in &held {
            let s = grid.blocks[block as usize] as usize;
            let block = block as usize;
            let (bx, bz) = (block % blocks_x * b, block / blocks_x * b);
            for &e in &by_block[counts[s] as usize..counts[s + 1] as usize] {
                let ((road, i), span) = entries[e as usize];
                let [x0, z0, x1, z1] = span.map(|c| c as usize);
                for cz in z0.max(bz)..=z1.min(bz + b - 1) {
                    for cx in x0.max(bx)..=x1.min(bx + b - 1) {
                        let cell = &mut cells[(cz - bz) * b + cx - bx];
                        match cell.last_mut() {
                            Some(run) if run.road == road && run.first + run.count == i => {
                                run.count += 1;
                            }
                            _ => cell.push(Run {
                                road,
                                first: i,
                                count: 1,
                            }),
                        }
                    }
                }
            }
            for cell in &mut cells {
                runs.append(cell);
                starts.push(runs.len() as u32);
            }
        }
        runs.shrink_to_fit();
        let kept = held.len();
        Self {
            blocks: held,
            part: std::sync::Arc::new(Part::new(starts, runs, kept, b * b)),
        }
    }
}

/// A block's place in `RoadGrid::blocks` when its chunk is on the map but not here.
const BLOCK_NOT_HERE: u32 = u32::MAX - 1;

/// The most parts (groups) a grid is put together of (`assemble`).
pub(super) const MOST_PARTS: usize = (BLOCK_NOT_HERE >> PART_SHIFT) as usize - 1;

impl RoadGrid {
    pub(super) fn new(roads: &[Road], corners: &[Corner], layout: &Layout) -> Self {
        Self::of(roads, None, corners, None, layout, |_| true)
    }

    /// The grid over the chunks on the map `here` says are here (the others are
    /// `BLOCK_NOT_HERE`), from the roads and corners `road_ids` and `corner_ids` name
    /// (ascending; all if `None`): every one reaching into those blocks must be among
    /// them. A block's cells then hold what the whole map's grid holds there, in the same
    /// order.
    pub(super) fn of(
        roads: &[Road],
        road_ids: Option<&[u32]>,
        corners: &[Corner],
        corner_ids: Option<&[u32]>,
        layout: &Layout,
        here: impl Fn(usize) -> bool,
    ) -> Self {
        let blocks = Blocks::of(roads, road_ids, corners, corner_ids, layout, here);
        Self::assemble(layout, &[&blocks])
    }

    /// A grid over the layout's chunks without any block (`assemble` fills them in).
    fn shell(layout: &Layout) -> Self {
        let per_block = ((layout.side / ROAD_CELL).floor() as usize).max(1);
        let cell = layout.side / per_block as f32;
        Self {
            lo: layout.lo,
            cell,
            cells_x: layout.chunks_x * per_block,
            cells_z: layout.chunks_z * per_block,
            per_block,
            blocks_x: layout.chunks_x,
            blocks: (layout.edge.iter())
                .map(|&e| if e == OUT { u32::MAX } else { BLOCK_NOT_HERE })
                .collect(),
            parts: Vec::new(),
        }
    }

    /// The grid of the blocks `parts` hold (each block in one of them; the others on the
    /// map `BLOCK_NOT_HERE`): as `of` over all of them at once, to the bit. Their runs are
    /// shared, not copied.
    pub(super) fn assemble(layout: &Layout, parts: &[&Blocks]) -> Self {
        let mut grid = Self::shell(layout);
        assert!(parts.len() <= MOST_PARTS);
        for (p, part) in parts.iter().enumerate() {
            assert!(part.blocks.len() < 1 << PART_SHIFT);
            for (k, &block) in part.blocks.iter().enumerate() {
                grid.blocks[block as usize] = (p as u32) << PART_SHIFT | k as u32;
            }
            grid.parts.push(part.part.clone());
        }
        grid
    }

    /// Each kept block's place among the kept that cells `[x0, z0, x1, z1]` reach into.
    fn each_block(&self, span: [u32; 4], mut each: impl FnMut(usize)) {
        let b = self.per_block;
        let [x0, z0, x1, z1] = span.map(|c| c as usize / b);
        for bz in z0..=z1 {
            for bx in x0..=x1 {
                let slot = self.blocks[bz * self.blocks_x + bx];
                if slot < BLOCK_NOT_HERE {
                    each(slot as usize);
                }
            }
        }
    }

    /// The runs of cell `local` of block `code` (as `blocks` holds it).
    #[inline]
    fn runs(&self, code: u32, local: usize) -> &[Run] {
        let part = &self.parts[(code >> PART_SHIFT) as usize];
        let slot = (code & ((1 << PART_SHIFT) - 1)) as usize;
        &part.runs[part.range(slot, local, self.per_block * self.per_block)]
    }

    /// Cell (`cx`, `cz`)'s kept block (as `blocks` holds it) and its place in it, if its
    /// chunk is on the map.
    #[inline]
    fn place(&self, cx: usize, cz: usize) -> Option<(u32, usize)> {
        let b = self.per_block;
        let slot = self.blocks[cz / b * self.blocks_x + cx / b];
        if slot < BLOCK_NOT_HERE {
            Some((slot, cz % b * b + cx % b))
        } else {
            if slot == BLOCK_NOT_HERE {
                note_missing();
            }
            None
        }
    }

    /// The roads and corners (as numbered here: corners after the roads) whose entries
    /// reach into chunk `index`'s block, ascending.
    pub(super) fn in_block(&self, index: usize) -> Vec<u32> {
        let b = self.per_block;
        let slot = self.blocks[index];
        if slot >= BLOCK_NOT_HERE {
            return Vec::new();
        }
        let mut out: Vec<u32> = (0..b * b)
            .flat_map(|local| self.runs(slot, local))
            .map(|run| run.road)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Cell (`cx`, `cz`)'s place among the cells of the rectangle by block (each block's
    /// cells together), if its chunk is on the map.
    #[cfg(test)]
    fn kept(&self, cx: usize, cz: usize) -> Option<usize> {
        let b = self.per_block;
        let block = cz / b * self.blocks_x + cx / b;
        (self.blocks[block] != u32::MAX).then_some(block * b * b + cz % b * b + cx % b)
    }

    pub(super) fn cell(&self, p: Vec2) -> (usize, usize) {
        let index = |v: f32, count: usize| ((v / self.cell).max(0.0) as usize).min(count - 1);
        (
            index(p.x - self.lo.x, self.cells_x),
            index(p.y - self.lo.y, self.cells_z),
        )
    }

    /// The entries of cell (`cx`, `cz`).
    pub(super) fn at(&self, cx: usize, cz: usize) -> impl Iterator<Item = (u32, u32)> + '_ {
        let runs = match self.place(cx, cz) {
            Some((code, local)) => self.runs(code, local),
            None => &[],
        };
        (runs.iter()).flat_map(|run| (run.first..run.first + run.count).map(|i| (run.road, i)))
    }

    /// The entries of `p`'s cell and the eight round it: every segment whose edge comes
    /// within `ROAD_CELL` + `JOIN_REACH` of `p` (some twice).
    pub(super) fn around(&self, p: Vec2) -> impl Iterator<Item = (u32, u32)> + '_ {
        let (cx, cz) = self.cell(p);
        let (x0, x1) = (cx.saturating_sub(1), (cx + 1).min(self.cells_x - 1));
        let (z0, z1) = (cz.saturating_sub(1), (cz + 1).min(self.cells_z - 1));
        (z0..=z1).flat_map(move |z| (x0..=x1).flat_map(move |x| self.at(x, z)))
    }

    pub(super) fn near(&self, p: Vec2) -> impl Iterator<Item = (u32, u32)> + '_ {
        let (cx, cz) = self.cell(p);
        self.at(cx, cz)
    }

    /// The entries of every cell the box `lo`..`hi` reaches into (some several times).
    pub(super) fn in_box(&self, lo: Vec2, hi: Vec2) -> impl Iterator<Item = (u32, u32)> + '_ {
        let ((x0, z0), (x1, z1)) = (self.cell(lo), self.cell(hi));
        (z0..=z1).flat_map(move |z| (x0..=x1).flat_map(move |x| self.at(x, z)))
    }

    /// `near`'s entries as they're kept: per run, the road (or corner) and its segments.
    pub(super) fn runs_near(&self, p: Vec2) -> impl Iterator<Item = (u32, Range<usize>)> + '_ {
        let (cx, cz) = self.cell(p);
        let runs = match self.place(cx, cz) {
            Some((code, local)) => self.runs(code, local),
            None => &[],
        };
        (runs.iter()).map(|run| {
            (
                run.road,
                run.first as usize..(run.first + run.count) as usize,
            )
        })
    }

    /// The heap it holds (bytes).
    #[cfg(test)]
    pub(super) fn memory(&self) -> usize {
        self.blocks.capacity() * 4 + self.parts.iter().map(|p| p.memory()).sum::<usize>()
    }
}

/// Ribbons along the roads, set on the ground as the physics sees it and meshed per chunk,
/// and the bridges' structure under and beside their decks.
pub struct RoadRibbons {
    /// Per chunk, the (road, point) pairs whose quads start there, as runs of one road's
    /// points after another (road, first, count; see `segments`). Of the roads alone, so
    /// shared by a streamed map's ribbons made again (`again`).
    by_chunk: std::sync::Arc<Vec<Vec<[u32; 3]>>>,
    /// Per chunk, the corners whose first point is in it (shared as `by_chunk`).
    pub(super) corners: std::sync::Arc<Vec<Vec<usize>>>,
    /// Per chunk, the foot bridges' piers standing in it.
    piers: Vec<Vec<Pier>>,
    /// The chunks whose piers aren't known (a streamed map's: a pier's place needed ground
    /// that isn't here), each once.
    unsure: Vec<usize>,
}

impl RoadRibbons {
    pub fn new(terrain: &Terrain) -> Self {
        Self::again(None, terrain)
    }

    /// The ribbons of `terrain`, taking what's made of its roads alone from `old` (the
    /// same map's, its groups changed since) if given.
    pub fn again(old: Option<&RoadRibbons>, terrain: &Terrain) -> Self {
        let (by_chunk, corners) = match old {
            Some(old) => (old.by_chunk.clone(), old.corners.clone()),
            None => {
                let (by_chunk, corners) = Self::of_roads(terrain);
                (by_chunk.into(), corners.into())
            }
        };
        let (piers, unsure) = Self::piers(terrain);
        Self {
            by_chunk,
            corners,
            piers,
            unsure,
        }
    }

    /// Per chunk, the runs of road points and the corners starting in it.
    #[allow(clippy::type_complexity)]
    fn of_roads(terrain: &Terrain) -> (Vec<Vec<[u32; 3]>>, Vec<Vec<usize>>) {
        let mut by_chunk: Vec<Vec<[u32; 3]>> = vec![Vec::new(); terrain.chunk_count()];
        for (r, road) in terrain.roads.iter().enumerate() {
            for (i, p) in road.points[..road.points.len() - 1].iter().enumerate() {
                let (r, i) = (r as u32, i as u32);
                let runs = &mut by_chunk[terrain.chunk_at(*p)];
                match runs.last_mut() {
                    Some([road, first, count]) if *road == r && *first + *count == i => {
                        *count += 1;
                    }
                    _ => runs.push([r, i, 1]),
                }
            }
        }
        for runs in &mut by_chunk {
            runs.shrink_to_fit();
        }
        let mut corners = vec![Vec::new(); terrain.chunk_count()];
        for (c, corner) in terrain.corners.iter().enumerate() {
            corners[terrain.chunk_at(corner.points[0].xz())].push(c);
        }
        (by_chunk, corners)
    }

    /// Per chunk, the foot bridges' piers in it, and the chunks whose piers aren't known.
    fn piers(terrain: &Terrain) -> (Vec<Vec<Pier>>, Vec<usize>) {
        // (As `Terrain::piers`, each watched: one found with ground missing may be
        // elsewhere, anywhere along its bridge.)
        let mut piers = vec![Vec::new(); terrain.chunk_count()];
        let mut unsure = Vec::new();
        for (r, k) in terrain.pier_places() {
            let (pier, missed) = watch_missing(|| terrain.pier(r, k));
            if missed {
                let road = &terrain.roads[r];
                for pair in road.points.windows(2) {
                    let steps = (pair[0].distance(pair[1]) / 4.0).ceil().max(1.0) as usize;
                    for s in 0..=steps {
                        unsure
                            .push(terrain.chunk_at(pair[0].lerp(pair[1], s as f32 / steps as f32)));
                    }
                }
            } else if let Some(pier) = pier {
                piers[terrain.chunk_at(pier.center)].push(pier);
            }
        }
        unsure.sort_unstable();
        unsure.dedup();
        (piers, unsure)
    }

    /// The chunks whose piers aren't known (a streamed map's, where ground is missing).
    pub fn unsure(&self) -> &[usize] {
        &self.unsure
    }

    /// The (road, point) pairs whose quads start in chunk `index`, road by road, point by
    /// point.
    pub(super) fn segments(&self, index: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        (self.by_chunk[index].iter()).flat_map(|&[road, first, count]| {
            (first..first + count).map(move |i| (road as usize, i as usize))
        })
    }

    /// The ribbon quads starting in one chunk, into `mesh`, and the bridges' slabs,
    /// parapets and piers into `structure`. Ribbon vertices are at most `DRAPE_STEP` apart across
    /// the road (with one on the crown), each on the ground at the road's own level (its
    /// surface blended with overlapping roads; a bridge's deck, or what passes under it);
    /// waterways lie on the terrain.
    pub fn mesh(
        &self,
        terrain: &Terrain,
        index: usize,
        mesh: &mut FlatMesh,
        structure: &mut FlatMesh,
    ) {
        self.mesh_painted(terrain, index, mesh, structure, None);
    }

    /// `mesh`, and the road markings on the ribbons into `paint` (`markings.rs`: they lie
    /// on the ribbons' rows, and where a better road covers a ribbon there's none).
    pub fn mesh_painted(
        &self,
        terrain: &Terrain,
        index: usize,
        mesh: &mut FlatMesh,
        structure: &mut FlatMesh,
        paint: Option<(&crate::markings::Markings, &mut FlatMesh)>,
    ) {
        self.mesh_parts(terrain, index, mesh, structure, None, paint);
    }

    /// `mesh_painted`, the kerbs' faces into `kerbs` if given (the scenery's: they cast no
    /// shadow, the bridges do), else with the bridges into `structure`.
    pub fn mesh_parts(
        &self,
        terrain: &Terrain,
        index: usize,
        mesh: &mut FlatMesh,
        structure: &mut FlatMesh,
        mut kerbs: Option<&mut FlatMesh>,
        mut paint: Option<(&crate::markings::Markings, &mut FlatMesh)>,
    ) {
        for (r, i) in self.segments(index) {
            // Waterways are the water's surface (`Terrain::water_mesh`).
            if terrain.roads[r].kind == RoadKind::Water {
                continue;
            }
            let strip = Strip::new(terrain, r, i);
            let (road, fine, across) = (strip.road, strip.fine, strip.across);
            let rows: Vec<Vec<Vec3>> = (0..=fine).map(|k| strip.row(k, 0..=across)).collect();
            let color = road.kind_at(i).color();
            // Where a better road covers it, only what's left (no two ribbons on top of
            // each other, but for a sliver along the better one's edge).
            let covered = strip.covered(r);
            for pair in rows.windows(2) {
                let (near, far) = (&pair[0], &pair[1]);
                for j in 0..across {
                    let (a, b) = (near[j], near[j + 1]);
                    let (c, d) = (far[j], far[j + 1]);
                    for tri in quad_triangles([a, b, d, c], |v| v.xz(), 1) {
                        uncovered(tri, &covered, |tri| mesh.triangle(tri, color));
                    }
                }
            }
            if let Some((markings, paint)) = paint.as_mut() {
                markings.segment(&strip, r, &rows, &covered, paint);
            }
            let (near, far) = (&rows[0], &rows[fine]);
            if road.raised {
                let structure = match kerbs.as_deref_mut() {
                    Some(kerbs) => kerbs,
                    None => &mut *structure,
                };
                // The kerb's face down from its left edge (and from the ends), facing the
                // road, so nothing shows through under the sidewalk's edge.
                let down = Vec3::Y * KERB_FACE;
                for pair in rows.windows(2) {
                    let (a, b) = (pair[0][0], pair[1][0]);
                    let out = -strip.side(i).extend(0.0).xzy();
                    structure.facing([a, b, b - down], KERB_COLOR, out);
                    structure.facing([a, b - down, a - down], KERB_COLOR, out);
                }
                let n = road.points.len();
                for (row, first) in [(near, true), (far, false)] {
                    if (first && i != 0) || (!first && i + 2 != n) {
                        continue;
                    }
                    let ahead = (far[across / 2] - near[across / 2]).with_y(0.0);
                    let out = if first { -ahead } else { ahead };
                    for w in row.windows(2) {
                        let (a, b) = (w[0], w[1]);
                        structure.facing([a, b, b - down], KERB_COLOR, out);
                        structure.facing([a, b - down, a - down], KERB_COLOR, out);
                    }
                }
            }
            if road.bridge && road.kind != RoadKind::Water {
                let edges = |row: &[Vec3], i: usize| {
                    [(row[0], -strip.side(i)), (row[across], strip.side(i))]
                };
                bridge_segment(
                    edges(near, i),
                    edges(far, i + 1),
                    (i == 0, i + 2 == road.points.len()),
                    structure,
                );
            }
        }
        for pier in &self.piers[index] {
            pier.mesh(structure);
        }
        // (The corners are part of the ground: `cut`.)
    }
}

/// One segment of a road's ribbon as drawn: from point `i` to the next, in `fine` + 1 rows
/// across the road of `across` + 1 vertices each.
pub(crate) struct Strip<'a> {
    terrain: &'a Terrain,
    pub(crate) road: &'a Road,
    pub(crate) i: usize,
    /// Rows along: finer where there's more to see (twice on rough roads, four times
    /// around bumps and potholes).
    pub(crate) fine: usize,
    pub(crate) across: usize,
}

impl<'a> Strip<'a> {
    pub(crate) fn new(terrain: &'a Terrain, r: usize, i: usize) -> Self {
        let road = &terrain.roads[r];
        let fine = if road.feature_near(road.along[i], 1.0) {
            4
        } else if road.roughness >= 64.0 {
            2
        } else {
            1
        };
        let step = DRAPE_STEP / fine as f32;
        let width = road
            .width_at(road.along[i])
            .max(road.width_at(road.along[i + 1]));
        let across = 2 * (width / 2.0 / step).ceil().max(1.0) as usize;
        Self {
            terrain,
            road,
            i,
            fine,
            across,
        }
    }

    fn width(&self, i: usize) -> f32 {
        self.road.width_at(self.road.along[i])
    }

    /// The centreline's point `i`; where the road starts beside its node (`Road::joints`)
    /// moved exactly onto the line across the node its ribbon and the other road's end on
    /// (the file's rounding puts it a centimetre or two off).
    fn centre(&self, i: usize) -> Vec2 {
        let (road, p) = (self.road, self.road.points[i]);
        let end = match i {
            0 => 0,
            i if i + 1 == road.points.len() => 1,
            _ => return p,
        };
        match (road.joints[end], road.joins[end]) {
            (Some(node), Some(on)) => p - on * (p - node).dot(on),
            _ => p,
        }
    }

    /// Half the road across at point `i`: where it meets another road's end at an angle,
    /// along the mitre between them, stretched to keep the width.
    fn side(&self, i: usize) -> Vec2 {
        let (points, n) = (&self.road.points, self.road.points.len());
        let tangent =
            (points[(i + 1).min(n - 1)] - points[i.saturating_sub(1)]).normalize_or_zero();
        let join = match i {
            0 => self.road.joins[0],
            i if i == n - 1 => self.road.joins[1],
            _ => None,
        };
        let (across, stretch) = match join {
            Some(mitre) => (mitre, 1.0 / mitre.dot(tangent).max(0.7)),
            None => (tangent, 1.0),
        };
        Vec2::new(-across.y, across.x) * stretch * self.width(i) / 2.0
    }

    /// Row `k`'s centre, half the road across from there to the right, and the centreline's
    /// height.
    fn frame(&self, k: usize) -> (Vec2, Vec2, f32) {
        let (road, i) = (self.road, self.i);
        // The last row is exactly the next segment's first (lerping to 1 can round off).
        let f = k as f32 / self.fine as f32;
        let mix = |a: f32, b: f32| if k == self.fine { b } else { a + (b - a) * f };
        let mix2 = |a: Vec2, b: Vec2| if k == self.fine { b } else { a.lerp(b, f) };
        let centre = mix2(self.centre(i), self.centre(i + 1));
        let here = road.width_at(mix(road.along[i], road.along[i + 1]));
        let (near, far) = (self.side(i), self.side(i + 1));
        let stretch = mix(
            near.length() / self.width(i),
            far.length() / self.width(i + 1),
        );
        let side = mix2(near, far).normalize_or_zero() * stretch * here;
        (centre, side, mix(road.heights[i], road.heights[i + 1]))
    }

    /// The ribbon in the xz plane, as convex pieces (counter-clockwise) between its rows,
    /// moved `inset` in from its sides and from the road's ends.
    fn pieces(&self, inset: f32) -> impl Iterator<Item = Vec<Vec2>> + '_ {
        let edges = move |k: usize, inset: f32| {
            let (centre, side, _) = self.frame(k);
            let side = side * (1.0 - inset / side.length().max(1e-3));
            [centre - side, centre + side]
        };
        let n = self.road.points.len();
        (0..self.fine).flat_map(move |k| {
            let ([l0, r0], [l1, r1]) = (edges(k, 0.0), edges(k + 1, 0.0));
            if crossed([l0, r0, r1, l1]) {
                // Column by column, exactly as drawn (the rows are straight; moved in, the
                // columns' hulls aren't inside the drawn ones).
                let across = self.across;
                let at = move |l: Vec2, r: Vec2, j: usize| l.lerp(r, j as f32 / across as f32);
                return (0..across)
                    .flat_map(|j| {
                        let (a, b) = (at(l0, r0, j), at(l0, r0, j + 1));
                        let (c, d) = (at(l1, r1, j), at(l1, r1, j + 1));
                        convex([a, b, d, c])
                    })
                    .collect();
            }
            let ([mut l0, mut r0], [mut l1, mut r1]) = (edges(k, inset), edges(k + 1, inset));
            let first = self.i == 0 && k == 0 && self.road.joins[0].is_none();
            let last = self.i + 2 == n && k + 1 == self.fine && self.road.joins[1].is_none();
            let ahead = ((l1 + r1) - (l0 + r0)).normalize_or_zero() * inset;
            if first {
                (l0, r0) = (l0 + ahead, r0 + ahead);
            }
            if last {
                (l1, r1) = (l1 - ahead, r1 - ahead);
            }
            convex([l0, r0, r1, l1])
        })
    }

    /// What of this segment better roads cover (see `outranks`), as convex pieces
    /// (counter-clockwise, `SEAM_OVERLAP` in from their edges). Bridges and waterways
    /// cover nothing and are never covered.
    pub(crate) fn covered(&self, r: usize) -> Vec<Vec<Vec2>> {
        let (terrain, road, i) = (self.terrain, self.road, self.i);
        if !level(road) {
            return Vec::new();
        }
        // Mitred ends are stretched up to 1/0.7.
        let reach = road.widest() / 2.0 / 0.7 + 0.1;
        let (p, q) = (road.points[i], road.points[i + 1]);
        terrain.covered_in(p.min(q) - reach, p.max(q) + reach, |b| {
            b != r && outranks(&terrain.roads, b, r)
        })
    }
}

/// A road on the ground's level: not a bridge or a waterway.
fn level(road: &Road) -> bool {
    !road.bridge && road.kind != RoadKind::Water
}

impl Terrain {
    /// What the roads on the ground (not bridges or waterways) that `over` picks cover
    /// between `lo` and `hi`, as convex pieces (counter-clockwise, `SEAM_OVERLAP` in from
    /// their edges).
    pub(super) fn covered_in(
        &self,
        lo: Vec2,
        hi: Vec2,
        over: impl Fn(usize) -> bool,
    ) -> Vec<Vec<Vec2>> {
        let mut found: Vec<(usize, usize)> = (self.road_grid.in_box(lo, hi))
            .map(|(b, j)| (b as usize, j as usize))
            .filter(|&(b, _)| self.roads.get(b).is_some_and(level) && over(b))
            .collect();
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .flat_map(|(b, j)| {
                Strip::new(self, b, j)
                    .pieces(SEAM_OVERLAP)
                    .filter(|piece| {
                        let (a, z) = bounds(piece);
                        a.x <= hi.x && a.y <= hi.y && z.x >= lo.x && z.y >= lo.y
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

impl<'a> Strip<'a> {
    /// Row `k`'s vertices `js` (0 at the left edge, `across` at the right one).
    pub(crate) fn row(&self, k: usize, js: impl Iterator<Item = usize>) -> Vec<Vec3> {
        let (road, terrain) = (self.road, self.terrain);
        let (centre, side, level) = self.frame(k);
        js.map(|j| {
            let u = 2.0 * j as f32 / self.across as f32 - 1.0;
            let p = centre + side * u;
            // Looked up a little inside the edge, which may lie just outside the
            // segments' cover on a bend (and would drop off a bridge).
            let q = centre + side * u * 0.98;
            let ground = terrain.ground(q.x, q.y, level).height;
            Vec3::new(p.x, ground + road.kind.lift(), p.y)
        })
        .collect()
    }
}

/// 0 below 0, 1 above 1, smoothly between.
pub(super) fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The lower and upper corners of a polygon's bounding box.
pub(super) fn bounds(poly: &[Vec2]) -> (Vec2, Vec2) {
    poly.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
        (lo.min(*p), hi.max(*p))
    })
}

/// Twice a polygon's signed area (positive counter-clockwise).
fn area2(poly: &[Vec2]) -> f32 {
    (0..poly.len())
        .map(|k| poly[k].perp_dot(poly[(k + 1) % poly.len()]))
        .sum()
}

/// The triangles a quad between two of a ribbon's rows (its corners in order round it) is
/// cut into, the same wherever it stands for the ribbon (the drawn mesh, the ground's cut,
/// what a better road covers): convex, along the diagonal `usual` (0: corners 0 and 2, 1:
/// corners 1 and 3); bent past convex (one corner turning against the others: a tight
/// bend, a skewed mitre), along the diagonal inside it; crossed (`crossed`), all four
/// triangles: its whole hull. Cut one way and drawn another, the ground was cut where no
/// ribbon was drawn (holes at junctions).
pub(crate) fn quad_triangles<T: Copy>(
    quad: [T; 4],
    xz: impl Fn(T) -> Vec2,
    usual: usize,
) -> Vec<[T; 3]> {
    let turns = turns(quad.map(xz));
    let split = |k: usize| {
        [
            [quad[k], quad[k + 1], quad[k + 2]],
            [quad[k], quad[k + 2], quad[(k + 3) % 4]],
        ]
    };
    let (left, right) = (
        turns.iter().filter(|&&t| t > 0.0).count(),
        turns.iter().filter(|&&t| t < 0.0).count(),
    );
    match (left, right) {
        (1, 3) => split(turns.iter().position(|&t| t > 0.0).unwrap_or(0) % 2).to_vec(),
        (3, 1) => split(turns.iter().position(|&t| t < 0.0).unwrap_or(0) % 2).to_vec(),
        (2, 2) => [split(0), split(1)].concat(),
        _ => split(usual).to_vec(),
    }
}

/// Whether a quad's sides cross (a short segment whose rows at both ends, mitred, cross
/// each other): two corners turn one way and two the other.
pub(crate) fn crossed(quad: [Vec2; 4]) -> bool {
    let turns = turns(quad);
    turns.iter().filter(|&&t| t > 0.0).count() == 2
        && turns.iter().filter(|&&t| t < 0.0).count() == 2
}

/// How a quad turns at each corner (positive to the left).
fn turns(quad: [Vec2; 4]) -> [f32; 4] {
    [0, 1, 2, 3].map(|k| {
        let (a, b, c) = (quad[(k + 3) % 4], quad[k], quad[(k + 1) % 4]);
        (b - a).perp_dot(c - b)
    })
}

/// A quad as convex polygons, counter-clockwise: itself, or (bent past convex, on a
/// tight bend; crossed) its triangles (`quad_triangles`).
fn convex(quad: [Vec2; 4]) -> Vec<Vec<Vec2>> {
    let turns = turns(quad);
    let pieces = if turns.iter().all(|&t| t >= 0.0) || turns.iter().all(|&t| t <= 0.0) {
        vec![quad.to_vec()]
    } else {
        (quad_triangles(quad, |v| v, 0).into_iter())
            .map(|t| t.to_vec())
            .collect()
    };
    pieces
        .into_iter()
        .filter_map(|mut p| {
            let a = area2(&p);
            if a < 0.0 {
                p.reverse();
            }
            (a.abs() > 1e-6).then_some(p)
        })
        .collect()
}

/// The parts of convex polygon `p` outside convex polygon `q` (both counter-clockwise),
/// as convex polygons, into `out`.
fn subtract(p: Vec<Vec2>, q: &[Vec2], out: &mut Vec<Vec<Vec2>>) {
    let mut rest = p;
    for k in 0..q.len() {
        let (a, b) = (q[k], q[(k + 1) % q.len()]);
        // Inside q is left of a → b.
        let side = |v: Vec2| (b - a).perp_dot(v - a);
        let (mut inside, mut outside) = (Vec::new(), Vec::new());
        for m in 0..rest.len() {
            let (u, v) = (rest[m], rest[(m + 1) % rest.len()]);
            let (su, sv) = (side(u), side(v));
            if su >= 0.0 {
                inside.push(u);
            }
            if su <= 0.0 {
                outside.push(u);
            }
            if (su > 0.0 && sv < 0.0) || (su < 0.0 && sv > 0.0) {
                let x = u.lerp(v, su / (su - sv));
                inside.push(x);
                outside.push(x);
            }
        }
        if outside.len() >= 3 && area2(&outside) > 1e-6 {
            out.push(outside);
        }
        if inside.len() < 3 || area2(&inside) <= 1e-6 {
            return;
        }
        rest = inside;
    }
}

/// What of triangle `tri` lies outside the convex polygons `covered`, as triangles in its
/// plane, each to `emit` (the whole triangle if nothing covers it).
pub(crate) fn uncovered(tri: [Vec3; 3], covered: &[Vec<Vec2>], mut emit: impl FnMut([Vec3; 3])) {
    let flat = tri.map(|v| v.xz());
    let (lo, hi) = bounds(&flat);
    let mut over = covered.iter().filter(|q| {
        let (a, b) = bounds(q);
        a.x < hi.x && a.y < hi.y && b.x > lo.x && b.y > lo.y
    });
    let Some(first) = over.next() else {
        return emit(tri);
    };
    let det = (flat[1] - flat[0]).perp_dot(flat[2] - flat[0]);
    if det.abs() < 1e-9 {
        return emit(tri);
    }
    // Clipped near the triangle's first corner, where f32 has room for the decimals.
    let origin = flat[0];
    let local = |v: &Vec2| *v - origin;
    let start: Vec<Vec2> = flat.iter().map(local).collect();
    let start = if det < 0.0 {
        start.into_iter().rev().collect()
    } else {
        start
    };
    let mut pieces = vec![start];
    for q in std::iter::once(first).chain(over) {
        let q: Vec<Vec2> = q.iter().map(local).collect();
        let mut left = Vec::new();
        for piece in pieces {
            subtract(piece, &q, &mut left);
        }
        pieces = left;
        if pieces.is_empty() {
            return;
        }
    }
    // Heights on the triangle's plane.
    let (e1, e2) = (flat[1] - flat[0], flat[2] - flat[0]);
    let lift = |p: Vec2| {
        let (u, v) = (p.perp_dot(e2) / det, e1.perp_dot(p) / det);
        let y = tri[0].y + (tri[1].y - tri[0].y) * u + (tri[2].y - tri[0].y) * v;
        Vec3::new(p.x + origin.x, y, p.y + origin.y)
    };
    for piece in pieces {
        for k in 1..piece.len() - 1 {
            emit([lift(piece[0]), lift(piece[k]), lift(piece[k + 1])]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_roads_overlap_only_the_best_is_drawn() {
        let terrain = Terrain::baked();
        let ribbons = RoadRibbons::new(&terrain);
        // How far inside each road (on the ground or not) `p` is, where it's inside.
        let inside = |p: Vec2| {
            let mut found: Vec<(usize, f32)> = Vec::new();
            for (r, i) in terrain.road_grid.near(p) {
                let Some(road) = terrain.roads.get(r as usize) else {
                    continue;
                };
                let (a, b) = (road.points[i as usize], road.points[i as usize + 1]);
                let length = a.distance(b).max(1e-6);
                let t = (p - a).dot(b - a) / (length * length);
                // Ribbons end square.
                let n = road.points.len();
                if (t < 0.0 && i == 0) || (t > 1.0 && i as usize + 2 == n) {
                    continue;
                }
                let t = t.clamp(0.0, 1.0);
                let s = road.along[i as usize] + t * length;
                let margin = road.width_at(s) / 2.0 - a.lerp(b, t).distance(p);
                match found.iter_mut().find(|f| f.0 == r as usize) {
                    Some(f) => f.1 = f.1.max(margin),
                    None => found.push((r as usize, margin)),
                }
            }
            found.retain(|f| f.1 >= 0.0);
            found
        };
        let (mut checked, mut wrong) = (0, Vec::new());
        // At the junction the user found (a cobbled lane into Grubenweg), around Gerach
        // and in Baunach.
        for centre in [
            Vec2::new(-2945.5, -1939.2),
            Vec2::new(-2984.5, -2007.2),
            Vec2::new(-87.0, 2286.0),
        ] {
            let index = terrain.chunk_at(centre);
            let (mut roads, mut structure) = (FlatMesh::default(), FlatMesh::default());
            ribbons.mesh(&terrain, index, &mut roads, &mut structure);
            for (t, color) in roads.positions.chunks(3).zip(roads.colors.chunks(3)) {
                let c = t
                    .iter()
                    .fold(Vec2::ZERO, |c, v| c + Vec2::new(v[0], v[2]) / 3.0);
                let found = inside(c);
                let level = |r: usize| {
                    let road = &terrain.roads[r];
                    !road.bridge && road.kind != RoadKind::Water
                };
                if found.iter().any(|f| !level(f.0)) {
                    continue;
                }
                let best = found.iter().copied().reduce(|a, b| {
                    if outranks(&terrain.roads, b.0, a.0) {
                        b
                    } else {
                        a
                    }
                });
                if let Some((r, _)) = best.filter(|b| b.1 > 0.1 && found.len() > 1) {
                    checked += 1;
                    if color[0] != terrain.roads[r].kind.color() {
                        wrong.push(c);
                    }
                }
            }
        }
        assert!(
            checked > 200,
            "only {checked} triangles where roads overlap"
        );
        assert!(
            wrong.is_empty(),
            "{} of {checked} triangles show a lesser road, e.g. {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(8)]
        );
    }

    /// Gerach's road grid (its groups' blocks together) holds in every cell exactly the
    /// entries, in the same order, of a grid built the plain way (a list per cell, every
    /// entry pushed into each cell its box covers): every lookup (`at`, `near`, `around`)
    /// answers as that did.
    #[test]
    fn the_road_grid_holds_what_lists_per_cell_would() {
        let terrain = Terrain::baked();
        let grid = &terrain.road_grid;
        let b = grid.per_block;
        let mut lists: Vec<Vec<(u32, u32)>> = vec![Vec::new(); grid.blocks.len() * b * b];
        let mut put = |lo: Vec2, hi: Vec2, entry| {
            let ((x0, z0), (x1, z1)) = (grid.cell(lo), grid.cell(hi));
            for cz in z0..=z1 {
                for cx in x0..=x1 {
                    if let Some(k) = grid.kept(cx, cz) {
                        lists[k].push(entry);
                    }
                }
            }
        };
        for (r, road) in terrain.roads.iter().enumerate() {
            for (i, pair) in road.points.windows(2).enumerate() {
                let reach = if road.kind == RoadKind::Water {
                    let banks = water::reach(road.width) + water::BANKS;
                    Vec2::splat(banks.max(road.widest() / 2.0 + JOIN_REACH))
                } else {
                    Vec2::splat(road.widest() / 2.0 + JOIN_REACH)
                };
                let (lo, hi) = (pair[0].min(pair[1]) - reach, pair[0].max(pair[1]) + reach);
                put(lo, hi, (r as u32, i as u32));
            }
        }
        for (c, corner) in terrain.corners.iter().enumerate() {
            let (lo, hi) = (corner.points.iter()).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
                (lo.min(p.xz()), hi.max(p.xz()))
            });
            put(lo, hi, ((terrain.roads.len() + c) as u32, 0));
        }
        assert!((grid.parts.iter()).all(|p| matches!(p.starts, Starts::Blocks { .. })));
        let mut entries = 0;
        for cz in 0..grid.cells_z {
            for cx in 0..grid.cells_x {
                let here: Vec<(u32, u32)> = grid.at(cx, cz).collect();
                let want = grid.kept(cx, cz).map_or(&[][..], |k| &lists[k][..]);
                assert_eq!(here, want, "cell ({cx}, {cz})");
                entries += here.len();
            }
        }
        assert!(entries > 10_000_000, "{entries}");
        let runs: usize = grid.parts.iter().map(|p| p.runs.len()).sum();
        assert!(runs * 5 < entries, "{runs} runs");
    }

    /// A block whose runs don't fit `u16` offsets keeps a start per cell, and answers the
    /// same.
    #[test]
    fn a_crowded_road_grid_keeps_a_start_per_cell() {
        let terrain = Terrain::flat_road(0.0);
        let mut road = terrain.roads[0].clone();
        for list in [&mut road.heights, &mut road.along] {
            list.truncate(2);
        }
        road.points.truncate(2);
        let layout = &terrain.layout;
        let grid = RoadGrid::new(std::slice::from_ref(&road), &[], layout);
        // The same road over and over: every repeat a run of its own.
        let many: Vec<Road> = std::iter::repeat_n(road, 70_000).collect();
        let crowded = RoadGrid::new(&many, &[], layout);
        assert!(matches!(crowded.parts[0].starts, Starts::Cells(_)));
        assert!(matches!(grid.parts[0].starts, Starts::Blocks { .. }));
        for cz in 0..grid.cells_z {
            for cx in 0..grid.cells_x {
                let one: Vec<(u32, u32)> = grid.at(cx, cz).collect();
                let all: Vec<(u32, u32)> = crowded.at(cx, cz).collect();
                let first: Vec<(u32, u32)> = all.iter().copied().filter(|e| e.0 == 0).collect();
                assert_eq!(first, one);
                assert_eq!(all.len(), one.len() * 70_000);
            }
        }
    }
}
