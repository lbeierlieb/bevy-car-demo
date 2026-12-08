//! Softer land near roads for cars. Everywhere the lidar is box-filtered over 3 × 3 m (in
//! `bake`); within `NEAR` of a road for cars' edge it is a Gaussian (`SIGMA`) instead,
//! fading back to the box over `FADE`. The verges, embankments and slopes beside roads are
//! what cars drive onto, and the box leaves them bumpy on the 2 m grid (creases, short
//! breakovers: the game's ignored `terrain::tests::land_creases` measures them). This runs
//! before the roads are fitted (`roads::conform`), so the cuts, fills and shoulders the
//! bake makes keep their shape; the roads' own profiles sample the raw lidar.

use crate::roads::{Grid, Road, RoadKind};

/// Fully soft this near a road for cars' edge (m), fading to the box over `FADE` beyond.
pub const NEAR: f64 = 25.0;
pub const FADE: f64 = 10.0;
/// The Gaussian's standard deviation (m), on the lidar's 1 m lattice, cut at 3σ.
pub const SIGMA: f64 = 1.75;

/// Per grid vertex, how much of the Gaussian it takes (0 far from roads, 1 near them).
pub fn weights(roads: &[Road], grid: &Grid) -> Vec<f32> {
    let n = grid.cells_x + 1;
    let mut edge = vec![f64::INFINITY; n * (grid.cells_z + 1)];
    let reach = NEAR + FADE;
    let segments: Vec<_> = (roads.iter())
        .filter(|r| !r.path && r.kind != RoadKind::Water)
        .flat_map(|r| (0..r.points.len() - 1).map(move |i| (r, i)))
        .collect();
    // Bands of vertex rows, one per thread.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows_per = (grid.cells_z + 1).div_ceil(threads);
    std::thread::scope(|scope| {
        for (band, edge) in edge.chunks_mut(rows_per * n).enumerate() {
            let segments = &segments;
            scope.spawn(move || {
                let rows = band * rows_per..band * rows_per + edge.len() / n;
                for &(road, i) in segments {
                    let ((x0, z0), (x1, z1)) = (road.points[i], road.points[i + 1]);
                    let (dx, dz) = (x1 - x0, z1 - z0);
                    let len2 = (dx * dx + dz * dz).max(1e-9);
                    let (w0, w1) = (road.widths[i], road.widths[i + 1]);
                    let far = w0.max(w1) / 2.0 + reach;
                    let span = grid.span(z0.min(z1) - far, z0.max(z1) + far, true);
                    let (from, to) = (
                        (*span.start()).max(rows.start),
                        (*span.end() + 1).min(rows.end),
                    );
                    for iz in from..to {
                        for ix in grid.span(x0.min(x1) - far, x0.max(x1) + far, false) {
                            let (px, pz) = grid.vertex(ix, iz);
                            let t = (((px - x0) * dx + (pz - z0) * dz) / len2).clamp(0.0, 1.0);
                            let off = (px - x0 - dx * t).hypot(pz - z0 - dz * t);
                            let slot = &mut edge[(iz - rows.start) * n + ix];
                            *slot = slot.min(off - (w0 + (w1 - w0) * t) / 2.0);
                        }
                    }
                }
            });
        }
    });
    edge.iter()
        .map(|&e| {
            let t = ((e - NEAR) / FADE).clamp(0.0, 1.0);
            (1.0 - t * t * (3.0 - 2.0 * t)) as f32
        })
        .collect()
}

/// Blends each vertex's height (`heights`, the box-filtered lidar) towards the Gaussian of
/// the lidar (`sample`: height at a point in map metres) by its weight.
pub fn soften(
    heights: &mut [f64],
    grid: &Grid,
    weights: &[f32],
    sample: impl Fn(f64, f64) -> f64 + Sync,
) {
    // The lattice: 1 m, every `step`-th point a grid vertex.
    let step = grid.cell.round() as usize;
    assert!(step >= 1 && (grid.cell - step as f64).abs() < 1e-9);
    let reach = (3.0 * SIGMA).ceil() as usize;
    let kernel: Vec<f64> = {
        let raw: Vec<f64> = (0..=2 * reach)
            .map(|k| (-((k as f64 - reach as f64) / SIGMA).powi(2) / 2.0).exp())
            .collect();
        let sum: f64 = raw.iter().sum();
        raw.iter().map(|g| g / sum).collect()
    };
    let n = grid.cells_x + 1;
    let rows = grid.cells_z + 1;
    let (half_x, half_z) = (
        grid.cells_x as f64 * grid.cell / 2.0,
        grid.cells_z as f64 * grid.cell / 2.0,
    );
    // Lattice rows `m` (z = m − reach metres from the grid's first row) that a vertex row
    // with some weight needs.
    let lattice_rows = step * grid.cells_z + 1 + 2 * reach;
    let mut needed = vec![false; lattice_rows];
    for j in (0..rows).filter(|&j| weights[j * n..(j + 1) * n].iter().any(|&w| w > 0.0)) {
        needed[step * j..=step * j + 2 * reach].fill(true);
    }
    // Pass 1, along x: per needed lattice row, the filtered value at each vertex column.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut along_x: Vec<Vec<f32>> = vec![Vec::new(); lattice_rows];
    let per_thread = lattice_rows.div_ceil(threads);
    std::thread::scope(|scope| {
        for (t, out) in along_x.chunks_mut(per_thread).enumerate() {
            let (kernel, needed, sample) = (&kernel, &needed, &sample);
            scope.spawn(move || {
                let mut line = vec![0.0; step * grid.cells_x + 1 + 2 * reach];
                for (k, out) in out.iter_mut().enumerate() {
                    let m = t * per_thread + k;
                    if !needed[m] {
                        continue;
                    }
                    let z = m as f64 - reach as f64 - half_z;
                    for (l, h) in line.iter_mut().enumerate() {
                        *h = sample(l as f64 - reach as f64 - half_x, z);
                    }
                    *out = (0..n)
                        .map(|i| {
                            let window = &line[step * i..=step * i + 2 * reach];
                            window.iter().zip(kernel).map(|(h, g)| h * g).sum::<f64>() as f32
                        })
                        .collect();
                }
            });
        }
    });
    // Pass 2, along z, blended in by weight.
    for j in 0..rows {
        for i in 0..n {
            let w = weights[j * n + i] as f64;
            if w <= 0.0 {
                continue;
            }
            let soft: f64 = (0..=2 * reach)
                .map(|k| along_x[step * j + k][i] as f64 * kernel[k])
                .sum();
            let h = &mut heights[j * n + i];
            *h += (soft - *h) * w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_roads_bumps_are_softened_and_planes_kept() {
        let grid = Grid {
            cells_x: 60,
            cells_z: 60,
            cell: 2.0,
        };
        let n = grid.cells_x + 1;
        let points: Vec<(i64, (f64, f64))> =
            (0..=40).map(|k| (k, (-20.0 + k as f64, -40.0))).collect();
        let road = Road::new(RoadKind::Asphalt, 5.0, false, &points);
        let weights = weights(std::slice::from_ref(&road), &grid);
        let at = |x: f64, z: f64| {
            weights[grid.span(z, z, true).start() * n + grid.span(x, x, false).start()]
        };
        assert_eq!(at(0.0, -40.0), 1.0);
        assert_eq!(at(0.0, -40.0 + 2.5 + NEAR), 1.0);
        assert_eq!(at(0.0, -40.0 + 2.5 + NEAR + FADE + 0.5), 0.0);
        // A plane stays as it is.
        let plane = |x: f64, z: f64| 0.1 * x - 0.05 * z + 3.0;
        let mut heights: Vec<f64> = (0..n * n)
            .map(|v| {
                let (x, z) = grid.vertex(v % n, v / n);
                plane(x, z)
            })
            .collect();
        let before = heights.clone();
        soften(&mut heights, &grid, &weights, plane);
        assert!(
            heights
                .iter()
                .zip(&before)
                .all(|(a, b)| (a - b).abs() < 1e-4)
        );
        // Bumps 2 m apart are flattened near the road, kept far from it.
        let bumps = |x: f64, _: f64| (x * std::f64::consts::PI).cos() * 0.1;
        let mut heights = vec![0.05; n * n];
        soften(&mut heights, &grid, &weights, bumps);
        let near = grid.span(-40.0, -40.0, true).start() * n + n / 2;
        assert!(heights[near].abs() < 0.001);
        assert_eq!(heights[n * n - 1], 0.05);
    }
}
