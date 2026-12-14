//! Water: lakes and ponds get a level and a bed under it, waterways a surface height
//! along them and a bed carved below it. Shallow everywhere (`MAX_DEPTH`), with banks
//! no steeper than `BANK`, so a car always gets through (the game drags it by how deep
//! it wades). The game's `terrain.rs` works out a waterway's bed from its width the same
//! way (`depth`, `bottom`, `reach`): keep them alike.
//!
//! - A lake (a connected area of water cells) is level: the lidar's water surface (the
//!   middle of the heights inside it), at most the low tenth of its shore's heights
//!   (`LOW_SHORE`: the lowest few are often a ditch or a mapping slip, and pulled the
//!   whole lake under cliffs). One more than twice `LEVEL_REACH` across (rivers mapped as
//!   areas) instead takes the lidar's surface averaged within `SURFACE_REACH` of each
//!   point, smoothed (only ever lowered), so a long river falls along its length. The land
//!   in and around it is the bed: at the level on the lake's mapped outline, falling at
//!   `BANK` to `MAX_DEPTH` inside, rising at `BANK` outside up to `BANK_CUT` from it
//!   (never over the land there), so the waterline and the bank's foot follow the
//!   outline, not the cells' staircase. The vertices up to `RING` from a lake's (its
//!   ring) get its level too: the outline may lie beyond its cells, and the game draws
//!   the water over them.
//! - A waterway's surface is the land along its centre line (with the lakes' levels where
//!   it runs through one), smoothed and never rising along the way (ways run
//!   downstream); where waterways meet, the lowest. Its bed is `depth` under it across
//!   its `bottom`, rising at `BANK` to its surface at `reach` from the centre line and on
//!   beyond as a lake's bank (`BANK_CUT`, `CLIFF`) to the land; never
//!   more than `MAX_CARVE` below the land as it was (a stream mapped through a hill stays
//!   out of sight there), never inside a building or a lake. Roads are cut and filled
//!   afterwards, so where they cross without a bridge they stay on top (fords).

use crate::Point;
use crate::roads::{Road, RoadKind};
use crate::sparse::Sparse;

/// A waterway's depth, the half width of its flat bottom and how far its bed reaches from
/// its centre line, by its mapped width (the game's too).
pub use crate::format::water::bed_f64::{bottom, depth, reach};
/// The deepest any water gets (m), and how much banks rise per metre at most (the game's
/// too).
pub use crate::format::water::{BANK, MAX_DEPTH};
/// A lake's bed (and the shader's tint by the distance from the shore) follows its mapped
/// outline within this far of it (m; farther, the distance from its cells' edge).
const OUTLINE_REACH: f64 = 24.0;
/// The outline lies at most about this far beyond the cells' edge (m: a cell is the
/// lake's when its middle is inside).
const OUTLINE_SLACK: f64 = 1.5;
/// A lake's ring is this many vertices wide around its cells.
const RING: u8 = 2;
/// Land up to this far outside a lake's outline or a waterway's reach (m) is cut down to
/// its bed, rising at `BANK`, beyond it (in a lake's ring, a waterway's `CLIFF_REACH`) at
/// `CLIFF`: the bank's foot, where the water meets it, follows the water's outline, not
/// the 2 m cells.
const BANK_CUT: f64 = 3.0;
const CLIFF: f64 = 0.6;
const CLIFF_REACH: f64 = 2.0;
/// A lake more than twice this across (m) has a level falling along it (see the module's
/// notes).
const LEVEL_REACH: f64 = 150.0;
/// Such a lake's level is the lidar's water surface averaged this far around (m).
const SURFACE_REACH: f64 = 40.0;
/// A small lake's level is at most this share of its shore's heights up (the lowest few
/// are often a ditch or a mapping slip).
const LOW_SHORE: f64 = 0.1;
/// A waterway's bed is never carved deeper than this into the land (m).
const MAX_CARVE: f64 = 1.0;
/// A waterway's surface is averaged over this many points either side (about 1 m apart).
const SMOOTH: usize = 4;

/// The vertex grid the heights are on.
#[derive(Clone, Copy)]
pub struct Grid {
    pub cells_x: usize,
    pub cells_z: usize,
    pub cell: f64,
    /// The first vertex's place (m).
    pub lo: Point,
}

impl Grid {
    fn n(&self) -> usize {
        self.cells_x + 1
    }

    fn vertex(&self, ix: usize, iz: usize) -> Point {
        (
            ix as f64 * self.cell + self.lo.0,
            iz as f64 * self.cell + self.lo.1,
        )
    }

    /// The cell holding a point, if it's on the map.
    fn cell_at(&self, (x, z): Point) -> Option<(usize, usize)> {
        let (fx, fz) = ((x - self.lo.0) / self.cell, (z - self.lo.1) / self.cell);
        (fx >= 0.0 && fz >= 0.0 && fx < self.cells_x as f64 && fz < self.cells_z as f64)
            .then_some((fx as usize, fz as usize))
    }

    /// A value per vertex at a point, linearly between the cell's corners (on triangles
    /// split along the cell's diagonal from its low corner; the game splits full-detail
    /// cells by their heights, `split_bc`, but nothing here needs to match it exactly).
    pub fn at(&self, values: &[f64], p: Point) -> f64 {
        let n = self.n();
        self.at_with(|i, j| values[j * n + i], p)
    }

    /// The same of values per vertex given by `v(i, j)`.
    pub fn at_with(&self, v: impl Fn(usize, usize) -> f64, (x, z): Point) -> f64 {
        let fx = ((x - self.lo.0) / self.cell).clamp(0.0, self.cells_x as f64 - 1e-9);
        let fz = ((z - self.lo.1) / self.cell).clamp(0.0, self.cells_z as f64 - 1e-9);
        let (i, j) = (fx as usize, fz as usize);
        let (tx, tz) = (fx - i as f64, fz - j as f64);
        let (a, d) = (v(i, j), v(i + 1, j + 1));
        if tx > tz {
            let b = v(i + 1, j);
            a + (b - a) * tx + (d - b) * tz
        } else {
            let c = v(i, j + 1);
            a + (c - a) * tz + (d - c) * tx
        }
    }

    /// The vertex columns or rows from `lo` to `hi` along x (`along_z` false) or z.
    fn span(&self, lo: f64, hi: f64, along_z: bool) -> std::ops::RangeInclusive<usize> {
        let (first, count) = if along_z {
            (self.lo.1, self.cells_z)
        } else {
            (self.lo.0, self.cells_x)
        };
        let index = |v: f64| ((v - first) / self.cell).clamp(0.0, count as f64) as usize;
        index(lo)..=index(hi)
    }
}

/// The lakes' surface: per grid vertex its level (NaN where there's no lake) and how far
/// it is from the shore (m; 0 where there's no lake). Held only around the lakes
/// (`Sparse`), as are the work's own grids.
pub struct Lakes {
    pub levels: Sparse<f64>,
    pub shore: Sparse<f64>,
    /// Per grid vertex, whether it's a lake cell's corner (not only in a lake's ring).
    pub core: Sparse<bool>,
    /// Per lake: its area (m²), middle, and lowest and highest level.
    pub lakes: Vec<(f64, Point, f64, f64)>,
}

impl Lakes {
    /// The level at a point in a lake cell (all its corners wet), if it is in one.
    pub fn level_at(&self, grid: &Grid, classes: &[u8], water: u8, p: Point) -> Option<f64> {
        let (i, j) = grid.cell_at(p)?;
        (classes[j * grid.cells_x + i] == water)
            .then(|| grid.at_with(|i, j| self.levels.get(i, j), p))
    }
}

/// Finds the lakes in the land use (`water` cells), gives each its level and lowers or
/// raises the land in and around it to its bed, which follows the lakes' mapped
/// `outlines` (per area its rings, even-odd).
pub fn lakes(
    classes: &[u8],
    water: u8,
    outlines: &[Vec<Vec<Point>>],
    heights: &mut [f64],
    grid: &Grid,
) -> Lakes {
    let (cx, cz, n) = (grid.cells_x, grid.cells_z, grid.n());
    let wet_cell = |i: isize, j: isize| {
        i >= 0
            && j >= 0
            && (i as usize) < cx
            && (j as usize) < cz
            && classes[j as usize * cx + i as usize] == water
    };
    // Lakes as connected cells.
    let mut label = Sparse::new(cx, cz, u32::MAX);
    let mut count = 0u32;
    for start in 0..cx * cz {
        if classes[start] != water || label.at(start) != u32::MAX {
            continue;
        }
        let mut stack = vec![start];
        label.set(start % cx, start / cx, count);
        while let Some(c) = stack.pop() {
            let (i, j) = ((c % cx) as isize, (c / cx) as isize);
            for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i + di, j + dj);
                if wet_cell(a, b) {
                    let k = b as usize * cx + a as usize;
                    if label.get(a as usize, b as usize) == u32::MAX {
                        label.set(a as usize, b as usize, count);
                        stack.push(k);
                    }
                }
            }
        }
        count += 1;
    }
    // Per vertex: its lake (any wet cell around it), and whether it's on the shore (a dry
    // cell or the map's edge beside it).
    let mut lake_of = Sparse::new(n, cz + 1, u32::MAX);
    let mut on_shore = Sparse::new(n, cz + 1, false);
    for j in 0..=cz {
        for i in 0..=cx {
            let (mut dry, mut lake) = (false, u32::MAX);
            for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (ci, cj) = (i as isize - a, j as isize - b);
                if wet_cell(ci, cj) {
                    lake = label.get(ci as usize, cj as usize);
                } else {
                    dry = true;
                }
            }
            lake_of.set(i, j, lake);
            on_shore.set(i, j, dry && lake != u32::MAX);
        }
    }
    // Per lake: its vertices' bounds and its shore.
    let lakes = count as usize;
    let mut bounds = vec![(usize::MAX, usize::MAX, 0usize, 0usize); lakes];
    let mut shores: Vec<Vec<usize>> = vec![Vec::new(); lakes];
    lake_of.each_held(|i, j, lake| {
        if lake == u32::MAX {
            return;
        }
        let b = &mut bounds[lake as usize];
        *b = (b.0.min(i), b.1.min(j), b.2.max(i), b.3.max(j));
        if on_shore.get(i, j) {
            shores[lake as usize].push(j * n + i);
        }
    });
    let mut levels = Sparse::new(n, cz + 1, f64::NAN);
    let window = (LEVEL_REACH / grid.cell).round() as usize;
    let surface_window = (SURFACE_REACH / grid.cell).round() as usize;
    for lake in 0..lakes {
        let (i0, j0, i1, j1) = bounds[lake];
        let (w, h) = (i1 - i0 + 1, j1 - j0 + 1);
        let ours = |i: usize, j: usize| lake_of.get(i, j) == lake as u32;
        let median = |mut values: Vec<f64>, share: f64| {
            values.sort_by(f64::total_cmp);
            values
                .get(((values.len() as f64 * share) as usize).min(values.len().max(1) - 1))
                .copied()
        };
        // The lidar's water surface (the inside's middle height), at most a low share of
        // the shore's heights up.
        let mut inside = Vec::new();
        for j in j0..=j1 {
            for i in i0..=i1 {
                if ours(i, j) && !on_shore.get(i, j) {
                    inside.push(j * n + i);
                }
            }
        }
        let shore = median(
            shores[lake].iter().map(|&v| heights[v]).collect(),
            LOW_SHORE,
        );
        let middle = median(inside.iter().map(|&v| heights[v]).collect(), 0.5);
        let level = match (middle, shore) {
            (Some(m), Some(s)) => m.min(s),
            (m, s) => m.or(s).unwrap_or(0.0),
        };
        if w.max(h) <= 2 * window || inside.is_empty() {
            for j in j0..=j1 {
                for i in i0..=i1 {
                    if ours(i, j) {
                        levels.set(i, j, level);
                    }
                }
            }
            continue;
        }
        // A big one (a river): the inside's mean height within `SURFACE_REACH` of each
        // vertex (summed over the box), the lake's own level where there's none near.
        let (mut sum, mut count) = (vec![0.0; (w + 1) * (h + 1)], vec![0.0; (w + 1) * (h + 1)]);
        let mut at = vec![(0.0, 0.0); w * h];
        for &v in &inside {
            at[(v / n - j0) * w + v % n - i0] = (heights[v], 1.0);
        }
        for j in 0..h {
            for i in 0..w {
                let k = (j + 1) * (w + 1) + i + 1;
                let (value, one) = at[j * w + i];
                sum[k] = value + sum[k - 1] + sum[k - w - 1] - sum[k - w - 2];
                count[k] = one + count[k - 1] + count[k - w - 1] - count[k - w - 2];
            }
        }
        let boxed = |table: &[f64], i: usize, j: usize| {
            let (a, b) = (
                i.saturating_sub(surface_window),
                (i + surface_window + 1).min(w),
            );
            let (c, d) = (
                j.saturating_sub(surface_window),
                (j + surface_window + 1).min(h),
            );
            table[d * (w + 1) + b] - table[c * (w + 1) + b] - table[d * (w + 1) + a]
                + table[c * (w + 1) + a]
        };
        for j in j0..=j1 {
            for i in i0..=i1 {
                if ours(i, j) {
                    let (s, k) = (boxed(&sum, i - i0, j - j0), boxed(&count, i - i0, j - j0));
                    levels.set(i, j, if k > 0.5 { s / k } else { level });
                }
            }
        }
        // Smoothed, only ever lowered: each vertex at most its neighbours' mean.
        for _ in 0..30 {
            for j in j0..=j1 {
                for i in i0..=i1 {
                    if !ours(i, j) {
                        continue;
                    }
                    let (mut sum, mut k) = (0.0, 0.0);
                    for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (x, z) = (i as isize + a, j as isize + b);
                        if x < 0 || z < 0 || x as usize > cx || z as usize > cz {
                            continue;
                        }
                        let (x, z) = (x as usize, z as usize);
                        if ours(x, z) {
                            sum += levels.get(x, z);
                            k += 1.0;
                        }
                    }
                    if k > 0.0 {
                        levels.set(i, j, levels.get(i, j).min(sum / k));
                    }
                }
            }
        }
    }
    // How far each wet vertex is from the shore (chamfer distances: forward, then back).
    // Distances are never negative, so a vertex at 0 stays there: only the tiles holding
    // the lakes' insides are walked.
    let mut shore = Sparse::new(n, cz + 1, 0.0f64);
    lake_of.each_held(|i, j, lake| {
        if lake != u32::MAX && !on_shore.get(i, j) {
            shore.set(i, j, f64::INFINITY);
        }
    });
    let (c, d) = (grid.cell, grid.cell * std::f64::consts::SQRT_2);
    for j in 0..=cz {
        let spans: Vec<_> = shore.held_spans(j).collect();
        for i in spans.into_iter().flatten() {
            let mut best = shore.get(i, j);
            if i > 0 {
                best = best.min(shore.get(i - 1, j) + c);
            }
            if j > 0 {
                best = best.min(shore.get(i, j - 1) + c);
                if i > 0 {
                    best = best.min(shore.get(i - 1, j - 1) + d);
                }
                if i < cx {
                    best = best.min(shore.get(i + 1, j - 1) + d);
                }
            }
            shore.set(i, j, best);
        }
    }
    for j in (0..=cz).rev() {
        let spans: Vec<_> = shore.held_spans(j).collect();
        for i in spans.into_iter().rev().flat_map(|s| s.rev()) {
            let mut best = shore.get(i, j);
            if i < cx {
                best = best.min(shore.get(i + 1, j) + c);
            }
            if j < cz {
                best = best.min(shore.get(i, j + 1) + c);
                if i < cx {
                    best = best.min(shore.get(i + 1, j + 1) + d);
                }
                if i > 0 {
                    best = best.min(shore.get(i - 1, j + 1) + d);
                }
            }
            shore.set(i, j, best);
        }
    }
    // The ring: the dry vertices up to `RING` steps from a lake's, at its level (per
    // vertex how many steps; 0 in the lake).
    // (Only near the tiles holding lakes: the ring is narrower than a tile.)
    let mut ring = Sparse::new(n, cz + 1, 0u8);
    for step in 1..=RING {
        let had = |x: usize, z: usize, ring: &Sparse<u8>| {
            lake_of.get(x, z) != u32::MAX || (ring.get(x, z) > 0 && ring.get(x, z) < step)
        };
        for j in 0..=cz {
            for i in lake_of.near_held_spans(j).flatten() {
                if lake_of.get(i, j) != u32::MAX || ring.get(i, j) > 0 {
                    continue;
                }
                for (a, b) in [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (1, 1),
                    (-1, -1),
                    (1, -1),
                    (-1, 1),
                ] {
                    let (x, z) = (i as isize + a, j as isize + b);
                    if x < 0 || z < 0 || x as usize > cx || z as usize > cz {
                        continue;
                    }
                    let (x, z) = (x as usize, z as usize);
                    if had(x, z, &ring) {
                        levels.set(i, j, levels.get(x, z));
                        ring.set(i, j, step);
                        break;
                    }
                }
            }
        }
    }
    // The bed: by how far inside the mapped outline (near it), else the cells' edge.
    let mut core = Sparse::new(n, cz + 1, false);
    lake_of.each_held(|i, j, lake| core.set(i, j, lake != u32::MAX));
    let mut wanted = Sparse::new(n, cz + 1, false);
    for j in 0..=cz {
        for i in lake_of.near_held_spans(j).flatten() {
            wanted.set(i, j, core.get(i, j) || ring.get(i, j) > 0);
        }
    }
    let outline = outline_distances(outlines, grid, &wanted);
    wanted.each_held(|i, j, wanted| {
        if !wanted {
            return;
        }
        let v = j * n + i;
        let ring = ring.get(i, j);
        let cells = if ring > 0 {
            -grid.cell * ring as f64
        } else {
            shore.get(i, j)
        };
        let outline = outline.get(i, j);
        let inside = if outline.is_nan() {
            cells
        } else {
            outline.min(cells.max(0.0) + OUTLINE_SLACK)
        };
        // Outside, rising at `BANK` up to `BANK_CUT` from the outline, then at `CLIFF`:
        // the bank is cut down to it (where the outline is known; else next to the
        // cells), so its foot follows the outline too.
        let beyond = (-inside - BANK_CUT).max(0.0);
        let level = levels.get(i, j);
        let bed = (level - BANK * inside.max(-BANK_CUT) + CLIFF * beyond).max(level - MAX_DEPTH);
        let cut = !outline.is_nan() || ring <= 1;
        if on_shore.get(i, j) || ring > 0 || inside < 0.0 {
            if cut {
                heights[v] = bed.min(heights[v]);
            }
        } else {
            heights[v] = bed;
        }
        shore.set(i, j, inside.max(0.0));
    });
    let mut summary = vec![(0.0, (0.0, 0.0), f64::INFINITY, f64::NEG_INFINITY); lakes];
    label.each_held(|i, j, lake| {
        if lake != u32::MAX {
            let s = &mut summary[lake as usize];
            let (x, z) = grid.vertex(i, j);
            s.0 += grid.cell * grid.cell;
            s.1 = (s.1.0 + x, s.1.1 + z);
        }
    });
    lake_of.each_held(|i, j, lake| {
        if lake != u32::MAX {
            let s = &mut summary[lake as usize];
            let level = levels.get(i, j);
            (s.2, s.3) = (s.2.min(level), s.3.max(level));
        }
    });
    for s in &mut summary {
        let cells = s.0 / (grid.cell * grid.cell);
        s.1 = (
            s.1.0 / cells + grid.cell / 2.0,
            s.1.1 / cells + grid.cell / 2.0,
        );
    }
    Lakes {
        levels,
        shore,
        core,
        lakes: summary,
    }
}

/// How far inside the `outlines` (m, negative outside) each `wanted` vertex is, where one
/// is within `OUTLINE_REACH` (NaN elsewhere).
fn outline_distances(
    outlines: &[Vec<Vec<Point>>],
    grid: &Grid,
    wanted: &Sparse<bool>,
) -> Sparse<f64> {
    const BUCKET: f64 = 16.0;
    let key = |(x, z): Point| ((x / BUCKET).floor() as i64, (z / BUCKET).floor() as i64);
    let mut buckets: std::collections::HashMap<(i64, i64), Vec<(Point, Point)>> =
        Default::default();
    let mut bounds = Vec::new();
    for area in outlines {
        let mut area_bounds = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for ring in area {
            for (k, &a) in ring.iter().enumerate() {
                let b = ring[(k + 1) % ring.len()];
                let (lo, hi) = area_bounds;
                area_bounds = (
                    (lo.0.min(a.0), lo.1.min(a.1)),
                    (hi.0.max(a.0), hi.1.max(a.1)),
                );
                let (k0, k1) = (
                    key((a.0.min(b.0) - OUTLINE_REACH, a.1.min(b.1) - OUTLINE_REACH)),
                    key((a.0.max(b.0) + OUTLINE_REACH, a.1.max(b.1) + OUTLINE_REACH)),
                );
                for bz in k0.1..=k1.1 {
                    for bx in k0.0..=k1.0 {
                        buckets.entry((bx, bz)).or_default().push((a, b));
                    }
                }
            }
        }
        bounds.push(area_bounds);
    }
    let inside = |p: Point| {
        outlines.iter().zip(&bounds).any(|(area, (lo, hi))| {
            p.0 >= lo.0
                && p.1 >= lo.1
                && p.0 <= hi.0
                && p.1 <= hi.1
                && area
                    .iter()
                    .filter(|ring| crate::terrain::inside(ring, p))
                    .count()
                    % 2
                    == 1
        })
    };
    let distance = |p: Point| {
        let Some(edges) = buckets.get(&key(p)) else {
            return f64::NAN;
        };
        let d = (edges.iter())
            .map(|&(a, b)| {
                let (dx, dz) = (b.0 - a.0, b.1 - a.1);
                let len2 = (dx * dx + dz * dz).max(1e-12);
                let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0);
                (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dz * t)
            })
            .fold(f64::INFINITY, f64::min);
        if d > OUTLINE_REACH {
            f64::NAN
        } else if inside(p) {
            d
        } else {
            -d
        }
    };
    let mut out = Sparse::new(grid.n(), grid.cells_z + 1, f64::NAN);
    wanted.each_held(|i, j, wanted| {
        if wanted {
            out.set(i, j, distance(grid.vertex(i, j)));
        }
    });
    out
}

/// Sets every waterway's surface heights and carves their beds into `heights`, outside
/// `buildings` (outlines) and the lakes.
pub fn waterways(
    roads: &mut [Road],
    lakes: &Lakes,
    classes: &[u8],
    water: u8,
    buildings: &[&[Point]],
    heights: &mut [f64],
    grid: &Grid,
) {
    let n = grid.n();
    let in_lake = |p: Point| lakes.level_at(grid, classes, water, p);
    // Surfaces: the land along the centre line (a lake's level in one), averaged, never
    // rising along the way.
    let ways: Vec<usize> = (0..roads.len())
        .filter(|&r| roads[r].kind == RoadKind::Water)
        .collect();
    for &r in &ways {
        let road = &mut roads[r];
        let raw: Vec<f64> = (road.points.iter())
            .map(|&p| in_lake(p).unwrap_or_else(|| grid.at(heights, p)))
            .collect();
        let count = raw.len();
        road.heights = (0..count)
            .map(|i| {
                let (a, b) = (i.saturating_sub(SMOOTH), (i + SMOOTH).min(count - 1));
                raw[a..=b].iter().sum::<f64>() / (b - a + 1) as f64
            })
            .collect();
        downhill(&mut road.heights);
    }
    // Where waterways share a mapped point, the lowest of their heights there.
    for _ in 0..3 {
        let mut lowest: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
        for &r in &ways {
            for (node, h) in roads[r].nodes.iter().zip(&roads[r].heights) {
                if let Some(node) = node {
                    let entry = lowest.entry(*node).or_insert(*h);
                    *entry = entry.min(*h);
                }
            }
        }
        for &r in &ways {
            let road = &mut roads[r];
            for (node, h) in road.nodes.iter().zip(road.heights.iter_mut()) {
                if let Some(low) = node.and_then(|node| lowest.get(&node)) {
                    *h = low.min(*h);
                }
            }
            downhill(&mut road.heights);
        }
    }
    // Vertices inside buildings keep their height.
    let mut housed = Sparse::new(n, grid.cells_z + 1, false);
    for outline in buildings {
        let (lo, hi) = outline.iter().fold(
            ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
            |(lo, hi), p| {
                (
                    (lo.0.min(p.0), lo.1.min(p.1)),
                    (hi.0.max(p.0), hi.1.max(p.1)),
                )
            },
        );
        for iz in grid.span(lo.1, hi.1, true) {
            for ix in grid.span(lo.0, hi.0, false) {
                if crate::terrain::inside(outline, grid.vertex(ix, iz)) {
                    housed.set(ix, iz, true);
                }
            }
        }
    }
    // The beds: per vertex the lowest bed over it, and the floor under that one.
    let mut bed = Sparse::new(n, grid.cells_z + 1, (f64::INFINITY, f64::NEG_INFINITY));
    for &r in &ways {
        let road = &roads[r];
        let (depth, bottom, reach) = (depth(road.width), bottom(road.width), reach(road.width));
        for (i, pair) in road.points.windows(2).enumerate() {
            let ((x0, z0), (x1, z1)) = (pair[0], pair[1]);
            if in_lake(pair[0]).is_some() && in_lake(pair[1]).is_some() {
                continue;
            }
            let (dx, dz) = (x1 - x0, z1 - z0);
            let len2 = (dx * dx + dz * dz).max(1e-9);
            let outer = reach + BANK_CUT + CLIFF_REACH;
            for iz in grid.span(z0.min(z1) - outer, z0.max(z1) + outer, true) {
                for ix in grid.span(x0.min(x1) - outer, x0.max(x1) + outer, false) {
                    if housed.get(ix, iz) || lakes.core.get(ix, iz) {
                        continue;
                    }
                    let (px, pz) = grid.vertex(ix, iz);
                    let t = (((px - x0) * dx + (pz - z0) * dz) / len2).clamp(0.0, 1.0);
                    let off = (px - x0 - dx * t).hypot(pz - z0 - dz * t);
                    if off >= outer {
                        continue;
                    }
                    let surface = road.heights[i] * (1.0 - t) + road.heights[i + 1] * t;
                    let rise = ((off - bottom) / (reach - bottom)).clamp(0.0, 1.0);
                    // Beyond the reach, the bank rising at `BANK`, then at `CLIFF`.
                    let out = (off - reach).max(0.0);
                    let bank = BANK * out.min(BANK_CUT) + CLIFF * (out - BANK_CUT).max(0.0);
                    let here = surface - depth * (1.0 - rise) + bank;
                    if here < bed.get(ix, iz).0 {
                        *bed.slot(ix, iz) = (here, surface - depth);
                    }
                }
            }
        }
    }
    bed.each_held(|i, j, (here, floor)| {
        if here.is_finite() {
            let h = &mut heights[j * n + i];
            *h = h.min(here).max(*h - MAX_CARVE).max(floor);
        }
    });
}

/// Lowers heights so they never rise along the way.
fn downhill(heights: &mut [f64]) {
    for i in 1..heights.len() {
        heights[i] = heights[i].min(heights[i - 1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_values_are_linear_on_the_cells_triangles() {
        let grid = Grid {
            cells_x: 2,
            lo: (-2.0, -2.0),
            cells_z: 2,
            cell: 2.0,
        };
        // A plane, and a bump in the middle vertex: both exact at the corners, the
        // plane everywhere.
        let plane: Vec<f64> = (0..9)
            .map(|v| (v % 3) as f64 * 0.5 + (v / 3) as f64)
            .collect();
        let mut bump = vec![0.0; 9];
        bump[4] = 1.0;
        for (k, (x, z)) in [
            (0, (-2.0, -2.0)),
            (4, (0.0, 0.0)),
            (8, (1.999999, 1.999999)),
        ] {
            assert!((grid.at(&bump, (x, z)) - bump[k]).abs() < 1e-5, "{k}");
        }
        for (x, z) in [(-1.5, -0.5), (-0.5, -1.5), (0.7, 1.3), (1.9, 0.1)] {
            let expected = (x + 2.0) / 2.0 * 0.5 + (z + 2.0) / 2.0;
            assert!((grid.at(&plane, (x, z)) - expected).abs() < 1e-9);
        }
        // Approaching the far corner (1, 1) of the first cell: its own value.
        assert!((grid.at(&bump, (-1e-9, -1e-9)) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn waterways_are_shallow_with_gentle_banks() {
        use crate::format::water::LEAST_DEPTH;
        assert_eq!(depth(0.8), LEAST_DEPTH);
        assert_eq!(depth(6.0), MAX_DEPTH);
        assert_eq!(depth(30.0), MAX_DEPTH);
        for width in [0.8, 1.5, 6.0, 12.0] {
            let bank = depth(width) / (reach(width) - bottom(width));
            assert!((bank - BANK).abs() < 1e-9 && depth(width) <= MAX_DEPTH);
        }
    }

    #[test]
    fn a_pond_is_level_at_its_lowest_shore_and_at_most_half_a_metre_deep() {
        // 20 × 20 cells of 2 m, a pond of 8 × 8 in the middle, on land sloping 1 cm per
        // metre along x.
        let grid = Grid {
            cells_x: 20,
            lo: (-20.0, -20.0),
            cells_z: 20,
            cell: 2.0,
        };
        let mut classes = vec![0u8; 400];
        for j in 6..14 {
            for i in 6..14 {
                classes[j * 20 + i] = 9;
            }
        }
        let mut heights: Vec<f64> = (0..21 * 21).map(|v| (v % 21) as f64 * 0.02).collect();
        let before = heights.clone();
        // Mapped along the cells' edges.
        let outline = vec![vec![vec![
            (-8.0, -8.0),
            (8.0, -8.0),
            (8.0, 8.0),
            (-8.0, 8.0),
        ]]];
        let lakes = lakes(&classes, 9, &outline, &mut heights, &grid);
        assert_eq!(lakes.lakes.len(), 1);
        // The shore's lowest vertex is at x index 6.
        let level = 6.0 * 0.02;
        for v in 0..21 * 21 {
            if lakes.levels.at(v).is_nan() {
                assert_eq!(heights[v], before[v]);
                continue;
            }
            assert!((lakes.levels.at(v) - level).abs() < 1e-9);
            let depth = level - heights[v];
            if lakes.core.at(v) {
                assert!(depth >= -1e-9 && depth <= MAX_DEPTH + 1e-9, "{depth}");
            } else {
                // The ring around it: its land as it was here.
                assert_eq!(heights[v], before[v]);
            }
        }
        // The middle is 8 m from the shore: the deepest.
        let middle = 10 * 21 + 10;
        assert_eq!(lakes.shore.at(middle), 8.0);
        assert!((level - heights[middle] - MAX_DEPTH).abs() < 1e-9);
    }

    #[test]
    fn a_ponds_waterline_follows_its_outline_not_the_cells() {
        // A round pond of 15 m off the grid's lines, in land 0.5 m over the lidar's water.
        let grid = Grid {
            cells_x: 40,
            lo: (-40.0, -40.0),
            cells_z: 40,
            cell: 2.0,
        };
        let (centre, radius) = ((0.7, 0.3), 15.0);
        let from_centre = |(x, z): Point| (x - centre.0).hypot(z - centre.1);
        let classes: Vec<u8> = (0..1600)
            .map(|c| {
                let (x, z) = grid.vertex(c % 40, c / 40);
                if from_centre((x + 1.0, z + 1.0)) < radius {
                    9
                } else {
                    0
                }
            })
            .collect();
        let mut heights: Vec<f64> = (0..41 * 41)
            .map(|v| {
                if from_centre(grid.vertex(v % 41, v / 41)) < radius {
                    1.0
                } else {
                    1.5
                }
            })
            .collect();
        let outline: Vec<Point> = (0..90)
            .map(|k| {
                let a = k as f64 / 90.0 * std::f64::consts::TAU;
                (centre.0 + radius * a.cos(), centre.1 + radius * a.sin())
            })
            .collect();
        let lakes = lakes(&classes, 9, &[vec![outline]], &mut heights, &grid);
        let mut near = 0;
        for v in 0..41 * 41 {
            let inside = radius - from_centre(grid.vertex(v % 41, v / 41));
            if lakes.levels.at(v).is_nan() || inside.abs() > 1.4 {
                continue;
            }
            // The bed crosses the level on the outline (a 90-gon: within 1 cm of the
            // circle).
            let depth = lakes.levels.at(v) - heights[v];
            assert!(
                (depth - BANK * inside).abs() < 0.12 * 0.02,
                "{inside} {depth}"
            );
            near += 1;
        }
        assert!(near > 40, "{near}");
    }

    #[test]
    fn a_stream_runs_downhill_in_a_bed_under_its_surface() {
        let grid = Grid {
            cells_x: 40,
            lo: (-40.0, -40.0),
            cells_z: 40,
            cell: 2.0,
        };
        // Land falling 2 cm per metre towards +x, with a 30 cm bump in the middle.
        let mut heights: Vec<f64> = (0..41 * 41)
            .map(|v| {
                let (x, z) = grid.vertex(v % 41, v / 41);
                5.0 - 0.02 * x
                    + if x.abs() < 3.0 && z.abs() < 3.0 {
                        0.3
                    } else {
                        0.0
                    }
            })
            .collect();
        let before = heights.clone();
        let points: Vec<(i64, Point)> = (0..=60).map(|k| (k, (-30.0 + k as f64, 0.0))).collect();
        let mut roads = vec![Road::new(RoadKind::Water, 1.5, false, &points)];
        let lakes = lakes(&vec![0; 1600], 9, &[], &mut heights, &grid);
        waterways(
            &mut roads,
            &lakes,
            &vec![0; 1600],
            9,
            &[],
            &mut heights,
            &grid,
        );
        let surface = &roads[0].heights;
        assert!(surface.windows(2).all(|w| w[1] <= w[0]));
        // On the centre line the bed lies its depth under the surface; at the reach the
        // land is as it was.
        let (x, z) = (-20.0, 0.0);
        let at = grid.at(&heights, (x, z));
        let i = roads[0].points.iter().position(|p| p.0 >= x).unwrap();
        assert!(
            (surface[i] - at - depth(1.5)).abs() < 0.02,
            "{} {}",
            surface[i],
            at
        );
        let far = (x, reach(1.5) + 2.0);
        assert_eq!(grid.at(&heights, far), grid.at(&before, far));
    }
}
