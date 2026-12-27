//! Parking lots: `amenity=parking` areas on the ground (not underground, multi-storey or
//! on a roof) become smooth areas of their own surface (asphalt unless `surface` says
//! otherwise): the game draws them on the terrain's own triangles, cut cleanly along
//! their outlines, and drives on them as their surface (see "Parking lots" in
//! `src/editor/CLAUDE.md`). They are for drifting and meeting: traffic keeps out (the
//! game's network), and their parking aisles are flagged (`Road::aisle`) and laid flat
//! (no crown).
//!
//! The terrain under a lot is levelled to a smooth surface following the ground gently
//! (`level`): a wide Gaussian of the heights inside its outline alone (so a bank beside it
//! doesn't pull it), on every vertex within `EDGE` of the outline (the cells it cuts are
//! wholly on the surface), fading back to the terrain over `BAND` beyond. It runs before
//! the roads are fitted, so the roads in a lot follow it; a road passing by keeps its own
//! profile (the change reaches the profiles only inside lots), and the terrain between is
//! fitted to both.

use crate::Point;
use crate::RoadKind;
use crate::geometry::{bounds, inside_rings, to_segment};
use crate::junctions::Lie;
use crate::osm::Tags;
use crate::roads::{Grid, Road};

/// The levelled surface's Gaussian, its standard deviation (m): kerbed islands, gullies
/// and lidar noise go, the lot's fall over tens of metres stays.
const SIGMA: f64 = 5.0;
/// Vertices this far outside the outline are on the surface too (m): every vertex of a
/// 2 m cell the outline cuts.
const EDGE: f64 = 3.0;
/// Beyond `EDGE` the surface fades back into the terrain over this far (m).
const BAND: f64 = 4.0;

/// A road's crown comes back over this far beyond a lot (m).
const CROWN: f64 = 4.0;

pub struct Lot {
    pub kind: RoadKind,
    /// Closed rings (outer and inner alike; filled with the even-odd rule).
    pub rings: Vec<Vec<Point>>,
}

/// The surface of a lot with these tags, if they make one: a parking area on the ground.
pub fn kind(tags: &Tags) -> Option<RoadKind> {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    if tag("amenity") != Some("parking") || tags.contains_key("building") {
        return None;
    }
    if matches!(
        tag("parking"),
        Some("underground" | "multi-storey" | "rooftop" | "carports" | "garage_boxes")
    ) || tag("layer")
        .and_then(|l| l.parse::<i32>().ok())
        .unwrap_or(0)
        != 0
    {
        return None;
    }
    Some(match tag("surface") {
        Some("gravel_turf") => RoadKind::Gravel,
        surface => crate::surface_kind(surface).unwrap_or(RoadKind::Asphalt),
    })
}

impl Lot {
    fn bounds(&self) -> (Point, Point) {
        bounds(self.rings.iter().flatten())
    }

    /// Whether `p` is inside (even-odd over the rings).
    pub fn contains(&self, p: Point) -> bool {
        inside_rings(&self.rings, p)
    }

    /// How far `p` is outside the outline (m; negative inside).
    fn outside(&self, p: Point) -> f64 {
        let mut nearest = f64::INFINITY;
        for w in self.rings.iter().flat_map(|r| r.windows(2)) {
            nearest = nearest.min(to_segment(p, w[0], w[1]));
        }
        if self.contains(p) { -nearest } else { nearest }
    }
}

/// The roads over a lot lie flat on it, as its aisles do: their crown gone inside it, coming
/// back over `CROWN` beyond its outline (the game draws and drives them as the lot's own
/// surface there, `lots::lay_roads`).
pub fn lay_flat(roads: &mut [Road], lots: &[Lot]) {
    for road in roads.iter_mut().filter(|r| r.drivable() && !r.bridge) {
        let (lo, hi) = bounds(&road.points);
        for lot in lots {
            let (a, b) = lot.bounds();
            if a.0 > hi.0 + CROWN || a.1 > hi.1 + CROWN || b.0 < lo.0 - CROWN || b.1 < lo.1 - CROWN
            {
                continue;
            }
            road.lies.resize(road.points.len(), Lie::default());
            for (p, lie) in road.points.iter().zip(&mut road.lies) {
                lie.crown = lie.crown.min((lot.outside(*p) / CROWN).clamp(0.0, 1.0));
            }
        }
    }
}

/// Levels the terrain `heights` (one per grid vertex) under the lots (see the module's
/// head). Each lot's surface is found from the heights as they were before any lot; where
/// two lots' reaches meet, the one nearer (by its weight) wins (nothing is written until
/// all are found). Returns the vertices inside a lot (sorted), each with its height before.
pub fn level(lots: &[Lot], heights: &mut [f64], grid: &Grid) -> Vec<(usize, f64)> {
    let n = grid.cells_x + 1;
    // Per vertex reached: the weight and the surface of the lot that has it.
    let mut best: std::collections::HashMap<usize, (f64, f64)> = Default::default();
    let reach = (3.0 * SIGMA / grid.cell).ceil() as isize;
    let kernel: Vec<f64> = (-reach..=reach)
        .flat_map(|dz| (-reach..=reach).map(move |dx| (dx, dz)))
        .map(|(dx, dz)| {
            let d2 = ((dx * dx + dz * dz) as f64) * grid.cell * grid.cell;
            (-d2 / (2.0 * SIGMA * SIGMA)).exp()
        })
        .collect();
    let side = (2 * reach + 1) as usize;
    let mut all_inside = std::collections::BTreeSet::new();
    for lot in lots {
        let (lo, hi) = lot.bounds();
        let out = EDGE + BAND;
        let (lo, hi) = ((lo.0 - out, lo.1 - out), (hi.0 + out, hi.1 + out));
        // The vertices inside, and how far outside the outline each one reached is.
        let mut inside = std::collections::HashSet::new();
        let mut reached = Vec::new();
        grid.each_vertex(lo, hi, |v, p| {
            let off = lot.outside(p);
            if off <= 0.0 {
                inside.insert(v);
            }
            if off < out {
                reached.push((v, off));
            }
        });
        all_inside.extend(inside.iter().copied());
        for (v, off) in reached {
            let (i, j) = ((v % n) as isize, (v / n) as isize);
            let (mut sum, mut weights) = (0.0, 0.0);
            for dz in -reach..=reach {
                for dx in -reach..=reach {
                    let (ii, jj) = (i + dx, j + dz);
                    if ii < 0 || jj < 0 || ii as usize >= n || jj as usize > grid.cells_z {
                        continue;
                    }
                    let u = jj as usize * n + ii as usize;
                    if inside.contains(&u) {
                        let k = kernel[(dz + reach) as usize * side + (dx + reach) as usize];
                        sum += k * heights[u];
                        weights += k;
                    }
                }
            }
            if weights <= 0.0 {
                continue;
            }
            let t = ((off - EDGE) / BAND).clamp(0.0, 1.0);
            let weight = 1.0 - t * t * (3.0 - 2.0 * t);
            let slot = best.entry(v).or_insert((0.0, 0.0));
            if weight > slot.0 {
                *slot = (weight, sum / weights);
            }
        }
    }
    let inside = all_inside.into_iter().map(|v| (v, heights[v])).collect();
    for (v, (weight, surface)) in best {
        heights[v] = heights[v] * (1.0 - weight) + surface * weight;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(half: f64) -> Lot {
        let ring = vec![
            (-half, -half),
            (half, -half),
            (half, half),
            (-half, half),
            (-half, -half),
        ];
        Lot {
            kind: RoadKind::Asphalt,
            rings: vec![ring],
        }
    }

    /// A lot on a slope with a kerbed island across its middle and a wall beside it: the
    /// island is smoothed away, the slope stays, and the wall outside doesn't pull the lot
    /// up (only the band beyond its edge moves).
    #[test]
    fn a_lot_is_levelled_gently() {
        let grid = Grid {
            cells_x: 60,
            cells_z: 60,
            cell: 2.0,
            lo: (-60.0, -60.0),
        };
        let n = grid.cells_x + 1;
        let ground = |(x, z): Point| {
            let island = if x.abs() < 1.5 && z.abs() < 15.0 {
                0.15
            } else {
                0.0
            };
            let wall = if x > 30.0 { 3.0 } else { 0.0 };
            0.02 * z + island + wall
        };
        let mut heights: Vec<f64> = (0..n * (grid.cells_z + 1))
            .map(|v| ground(grid.vertex(v % n, v / n)))
            .collect();
        level(&[square(20.0)], &mut heights, &grid);
        let at = |x: f64, z: f64| {
            let (i, j) = (((x + 60.0) / 2.0) as usize, ((z + 60.0) / 2.0) as usize);
            heights[j * n + i]
        };
        // The island is down to a few centimetres, the slope kept.
        assert!((at(0.0, 0.0) - 0.0).abs() < 0.05, "{}", at(0.0, 0.0));
        assert!((at(-10.0, 10.0) - 0.2).abs() < 0.02, "{}", at(-10.0, 10.0));
        // Near the wall the lot stays at its own level.
        assert!(at(18.0, 0.0).abs() < 0.05, "{}", at(18.0, 0.0));
        // Far off, nothing moved; on the wall past the band, neither.
        assert_eq!(at(-50.0, 0.0), ground((-50.0, 0.0)));
        assert_eq!(at(34.0, 0.0), ground((34.0, 0.0)));
    }

    #[test]
    fn only_lots_on_the_ground() {
        let tags = |pairs: &[(&str, &str)]| -> Tags {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let of = |pairs: &[(&str, &str)]| kind(&tags(pairs));
        assert!(of(&[("amenity", "parking")]) == Some(RoadKind::Asphalt));
        assert!(of(&[("amenity", "parking"), ("surface", "gravel")]) == Some(RoadKind::Gravel));
        assert!(of(&[("amenity", "parking"), ("parking", "underground")]).is_none());
        assert!(of(&[("amenity", "parking"), ("building", "yes")]).is_none());
        assert!(of(&[("amenity", "parking"), ("layer", "-1")]).is_none());
        assert!(of(&[("landuse", "retail")]).is_none());
    }
}
