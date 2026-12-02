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
//!   inside is the
//!   bed: `SHORE_RISE` over the level at the shore (never over the land there), falling at
//!   `BANK` to `MAX_DEPTH` under it, so the waterline cuts across the cells near the shore
//!   instead of running along their edges.
//! - A waterway's surface is the land along its centre line (with the lakes' levels where
//!   it runs through one), smoothed and never rising along the way (ways run
//!   downstream); where waterways meet, the lowest. Its bed is `depth` under it across
//!   its `bottom`, rising at `BANK` to the land at `reach` from the centre line; never
//!   more than `MAX_CARVE` below the land as it was (a stream mapped through a hill stays
//!   out of sight there), never inside a building or a lake. Roads are cut and filled
//!   afterwards, so where they cross without a bridge they stay on top (fords).

use crate::Point;
use crate::roads::{Road, RoadKind};

/// The deepest any water gets (m).
pub const MAX_DEPTH: f64 = 0.5;
/// A ditch's depth (m), the least a waterway has.
const LEAST_DEPTH: f64 = 0.25;
/// Banks rise this much per metre at most (a car crawling out in first climbs it).
pub const BANK: f64 = 0.12;
/// A lake's bed at its shore lies this far over its level (m): the waterline lies a little
/// inside, where the bed crosses the level, cutting across the cells (no staircase).
const SHORE_RISE: f64 = 0.1;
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

/// A waterway's depth from its mapped width: a ditch (0.8 m) `LEAST_DEPTH`, a river (6 m)
/// `MAX_DEPTH`.
pub fn depth(width: f64) -> f64 {
    (LEAST_DEPTH + (width - 0.8) / (6.0 - 0.8) * (MAX_DEPTH - LEAST_DEPTH))
        .clamp(LEAST_DEPTH, MAX_DEPTH)
}

/// Half the width of a waterway's flat bottom (m).
pub fn bottom(width: f64) -> f64 {
    (width / 2.0).max(0.5)
}

/// How far from its centre line a waterway's bed reaches (m): its bottom, then its bank.
pub fn reach(width: f64) -> f64 {
    bottom(width) + depth(width) / BANK
}

/// The vertex grid the heights are on.
#[derive(Clone, Copy)]
pub struct Grid {
    pub cells_x: usize,
    pub cells_z: usize,
    pub cell: f64,
}

impl Grid {
    fn n(&self) -> usize {
        self.cells_x + 1
    }

    fn vertices(&self) -> usize {
        self.n() * (self.cells_z + 1)
    }

    fn half(&self) -> Point {
        (
            self.cells_x as f64 * self.cell / 2.0,
            self.cells_z as f64 * self.cell / 2.0,
        )
    }

    fn vertex(&self, ix: usize, iz: usize) -> Point {
        let half = self.half();
        (
            ix as f64 * self.cell - half.0,
            iz as f64 * self.cell - half.1,
        )
    }

    /// The cell holding a point, if it's on the map.
    fn cell_at(&self, (x, z): Point) -> Option<(usize, usize)> {
        let half = self.half();
        let (fx, fz) = ((x + half.0) / self.cell, (z + half.1) / self.cell);
        (fx >= 0.0 && fz >= 0.0 && fx < self.cells_x as f64 && fz < self.cells_z as f64)
            .then_some((fx as usize, fz as usize))
    }

    /// A value per vertex at a point, linearly between the cell's corners (the triangles
    /// as the game splits them: along the cell's diagonal from its low corner).
    fn at(&self, values: &[f64], (x, z): Point) -> f64 {
        let half = self.half();
        let fx = ((x + half.0) / self.cell).clamp(0.0, self.cells_x as f64 - 1e-9);
        let fz = ((z + half.1) / self.cell).clamp(0.0, self.cells_z as f64 - 1e-9);
        let (i, j) = (fx as usize, fz as usize);
        let (tx, tz) = (fx - i as f64, fz - j as f64);
        let n = self.n();
        let v = |i: usize, j: usize| values[j * n + i];
        let (a, d) = (v(i, j), v(i + 1, j + 1));
        if tx > tz {
            a + (v(i + 1, j) - a) * (tx - tz) + (d - v(i + 1, j)) * tz
        } else {
            a + (v(i, j + 1) - a) * (tz - tx) + (d - v(i, j + 1)) * tx
        }
    }

    /// The vertex columns or rows from `lo` to `hi` along x (`along_z` false) or z.
    fn span(&self, lo: f64, hi: f64, along_z: bool) -> std::ops::RangeInclusive<usize> {
        let (half, count) = if along_z {
            (self.half().1, self.cells_z)
        } else {
            (self.half().0, self.cells_x)
        };
        let index = |v: f64| ((v + half) / self.cell).clamp(0.0, count as f64) as usize;
        index(lo)..=index(hi)
    }
}

/// The lakes' surface: per grid vertex its level (NaN where there's no lake) and how far
/// it is from the shore (m).
pub struct Lakes {
    pub levels: Vec<f64>,
    pub shore: Vec<f64>,
    /// Per lake: its area (m²), middle, and lowest and highest level.
    pub lakes: Vec<(f64, Point, f64, f64)>,
}

impl Lakes {
    /// The level at a point in a lake cell (all its corners wet), if it is in one.
    pub fn level_at(&self, grid: &Grid, classes: &[u8], water: u8, p: Point) -> Option<f64> {
        let (i, j) = grid.cell_at(p)?;
        (classes[j * grid.cells_x + i] == water).then(|| grid.at(&self.levels, p))
    }
}

/// Finds the lakes in the land use (`water` cells), gives each its level and lowers or
/// raises the land in it to its bed.
pub fn lakes(classes: &[u8], water: u8, heights: &mut [f64], grid: &Grid) -> Lakes {
    let (cx, cz, n) = (grid.cells_x, grid.cells_z, grid.n());
    let wet_cell = |i: isize, j: isize| {
        i >= 0
            && j >= 0
            && (i as usize) < cx
            && (j as usize) < cz
            && classes[j as usize * cx + i as usize] == water
    };
    // Lakes as connected cells.
    let mut label = vec![u32::MAX; cx * cz];
    let mut count = 0u32;
    for start in 0..cx * cz {
        if classes[start] != water || label[start] != u32::MAX {
            continue;
        }
        let mut stack = vec![start];
        label[start] = count;
        while let Some(c) = stack.pop() {
            let (i, j) = ((c % cx) as isize, (c / cx) as isize);
            for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i + di, j + dj);
                if wet_cell(a, b) {
                    let k = b as usize * cx + a as usize;
                    if label[k] == u32::MAX {
                        label[k] = count;
                        stack.push(k);
                    }
                }
            }
        }
        count += 1;
    }
    // Per vertex: its lake (any wet cell around it), and whether it's on the shore (a dry
    // cell or the map's edge beside it).
    let mut lake_of = vec![u32::MAX; grid.vertices()];
    let mut on_shore = vec![false; grid.vertices()];
    for j in 0..=cz {
        for i in 0..=cx {
            let mut dry = false;
            for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (ci, cj) = (i as isize - a, j as isize - b);
                if wet_cell(ci, cj) {
                    lake_of[j * n + i] = label[cj as usize * cx + ci as usize];
                } else {
                    dry = true;
                }
            }
            on_shore[j * n + i] = dry && lake_of[j * n + i] != u32::MAX;
        }
    }
    // Per lake: its vertices' bounds and its shore.
    let lakes = count as usize;
    let mut bounds = vec![(usize::MAX, usize::MAX, 0usize, 0usize); lakes];
    let mut shores: Vec<Vec<usize>> = vec![Vec::new(); lakes];
    for (v, &lake) in lake_of.iter().enumerate() {
        if lake == u32::MAX {
            continue;
        }
        let (i, j) = (v % n, v / n);
        let b = &mut bounds[lake as usize];
        *b = (b.0.min(i), b.1.min(j), b.2.max(i), b.3.max(j));
        if on_shore[v] {
            shores[lake as usize].push(v);
        }
    }
    let mut levels = vec![f64::NAN; grid.vertices()];
    let window = (LEVEL_REACH / grid.cell).round() as usize;
    let surface_window = (SURFACE_REACH / grid.cell).round() as usize;
    for lake in 0..lakes {
        let (i0, j0, i1, j1) = bounds[lake];
        let (w, h) = (i1 - i0 + 1, j1 - j0 + 1);
        let ours = |v: usize| lake_of[v] == lake as u32;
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
                let v = j * n + i;
                if ours(v) && !on_shore[v] {
                    inside.push(v);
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
                    if ours(j * n + i) {
                        levels[j * n + i] = level;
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
                if ours(j * n + i) {
                    let (s, k) = (boxed(&sum, i - i0, j - j0), boxed(&count, i - i0, j - j0));
                    levels[j * n + i] = if k > 0.5 { s / k } else { level };
                }
            }
        }
        // Smoothed, only ever lowered: each vertex at most its neighbours' mean.
        for _ in 0..30 {
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let v = j * n + i;
                    if lake_of[v] != lake as u32 {
                        continue;
                    }
                    let (mut sum, mut k) = (0.0, 0.0);
                    for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (x, z) = (i as isize + a, j as isize + b);
                        if x < 0 || z < 0 || x as usize > cx || z as usize > cz {
                            continue;
                        }
                        let u = z as usize * n + x as usize;
                        if lake_of[u] == lake as u32 {
                            sum += levels[u];
                            k += 1.0;
                        }
                    }
                    if k > 0.0 {
                        levels[v] = levels[v].min(sum / k);
                    }
                }
            }
        }
    }
    // How far each wet vertex is from the shore (chamfer distances: forward, then back).
    let mut shore = vec![0.0f64; grid.vertices()];
    for v in 0..grid.vertices() {
        shore[v] = if lake_of[v] == u32::MAX || on_shore[v] {
            0.0
        } else {
            f64::INFINITY
        };
    }
    let (c, d) = (grid.cell, grid.cell * std::f64::consts::SQRT_2);
    for j in 0..=cz {
        for i in 0..=cx {
            let v = j * n + i;
            let mut best = shore[v];
            if i > 0 {
                best = best.min(shore[v - 1] + c);
            }
            if j > 0 {
                best = best.min(shore[v - n] + c);
                if i > 0 {
                    best = best.min(shore[v - n - 1] + d);
                }
                if i < cx {
                    best = best.min(shore[v - n + 1] + d);
                }
            }
            shore[v] = best;
        }
    }
    for j in (0..=cz).rev() {
        for i in (0..=cx).rev() {
            let v = j * n + i;
            let mut best = shore[v];
            if i < cx {
                best = best.min(shore[v + 1] + c);
            }
            if j < cz {
                best = best.min(shore[v + n] + c);
                if i < cx {
                    best = best.min(shore[v + n + 1] + d);
                }
                if i > 0 {
                    best = best.min(shore[v + n - 1] + d);
                }
            }
            shore[v] = best;
        }
    }
    // The bed.
    for v in 0..grid.vertices() {
        if lake_of[v] != u32::MAX {
            let bed = (levels[v] + SHORE_RISE - BANK * shore[v]).max(levels[v] - MAX_DEPTH);
            heights[v] = if on_shore[v] {
                bed.min(heights[v])
            } else {
                bed
            };
        }
    }
    let mut summary = vec![(0.0, (0.0, 0.0), f64::INFINITY, f64::NEG_INFINITY); lakes];
    for (c, &lake) in label.iter().enumerate() {
        if lake != u32::MAX {
            let s = &mut summary[lake as usize];
            let (x, z) = grid.vertex(c % cx, c / cx);
            s.0 += grid.cell * grid.cell;
            s.1 = (s.1.0 + x, s.1.1 + z);
        }
    }
    for (v, &lake) in lake_of.iter().enumerate() {
        if lake != u32::MAX {
            let s = &mut summary[lake as usize];
            (s.2, s.3) = (s.2.min(levels[v]), s.3.max(levels[v]));
        }
    }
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
        lakes: summary,
    }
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
    let mut housed = vec![false; grid.vertices()];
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
                    housed[iz * n + ix] = true;
                }
            }
        }
    }
    // The beds: per vertex the lowest bed over it, and the floor under that one.
    let mut bed = vec![(f64::INFINITY, f64::NEG_INFINITY); grid.vertices()];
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
            for iz in grid.span(z0.min(z1) - reach, z0.max(z1) + reach, true) {
                for ix in grid.span(x0.min(x1) - reach, x0.max(x1) + reach, false) {
                    let v = iz * n + ix;
                    if housed[v] || !lakes.levels[v].is_nan() {
                        continue;
                    }
                    let (px, pz) = grid.vertex(ix, iz);
                    let t = (((px - x0) * dx + (pz - z0) * dz) / len2).clamp(0.0, 1.0);
                    let off = (px - x0 - dx * t).hypot(pz - z0 - dz * t);
                    if off >= reach {
                        continue;
                    }
                    let surface = road.heights[i] * (1.0 - t) + road.heights[i + 1] * t;
                    let rise = ((off - bottom) / (reach - bottom)).clamp(0.0, 1.0);
                    let here = surface - depth * (1.0 - rise);
                    if here < bed[v].0 {
                        bed[v] = (here, surface - depth);
                    }
                }
            }
        }
    }
    for (h, &(here, floor)) in heights.iter_mut().zip(&bed) {
        if here.is_finite() {
            *h = h.min(here).max(*h - MAX_CARVE).max(floor);
        }
    }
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
    fn waterways_are_shallow_with_gentle_banks() {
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
        let lakes = lakes(&classes, 9, &mut heights, &grid);
        assert_eq!(lakes.lakes.len(), 1);
        // The shore's lowest vertex is at x index 6.
        let level = 6.0 * 0.02;
        for v in 0..21 * 21 {
            if lakes.levels[v].is_nan() {
                assert_eq!(heights[v], before[v]);
                continue;
            }
            assert!((lakes.levels[v] - level).abs() < 1e-9);
            let depth = level - heights[v];
            assert!(
                depth >= -SHORE_RISE - 1e-9 && depth <= MAX_DEPTH + 1e-9,
                "{depth}"
            );
        }
        // The middle is 8 m from the shore: the deepest.
        let middle = 10 * 21 + 10;
        assert_eq!(lakes.shore[middle], 8.0);
        assert!((level - heights[middle] - MAX_DEPTH).abs() < 1e-9);
    }

    #[test]
    fn a_stream_runs_downhill_in_a_bed_under_its_surface() {
        let grid = Grid {
            cells_x: 40,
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
        let lakes = lakes(&vec![0; 1600], 9, &mut heights, &grid);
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
