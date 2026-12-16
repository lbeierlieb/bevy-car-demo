//! The curbed corners between roads at junctions: a `Corner`'s fan, its outline and its
//! surface, and how its spokes' heights are set to follow the roads
//! (`Terrain::settle_corners`).

use super::*;
use crate::maths;

/// The inside of a turn between two roads leaving a junction, filled out to an arc: a fan
/// of triangles around its first point (x, height, z). Its surface is divided along the
/// fan's spokes (from the first point to each of the arc's), and its heights there follow
/// the roads' surface where they meet them (`Terrain::settle_corners`).
#[derive(Clone)]
pub struct Corner {
    pub kind: RoadKind,
    pub points: Vec<Vec3>,
    /// How many pieces each spoke is divided into, and per spoke the heights at its
    /// division points, from the first point out (empty: the fan's flat triangles).
    pub(super) divisions: usize,
    pub(super) spokes: Vec<Vec<f32>>,
}

impl Corner {
    pub(super) fn new(kind: RoadKind, points: Vec<Vec3>) -> Self {
        Self {
            kind,
            points,
            divisions: 1,
            spokes: Vec::new(),
        }
    }

    /// Division point `k` of spoke `s` (to arc point `s`), at its height.
    fn spoke_point(&self, s: usize, k: usize) -> Vec3 {
        let (e, b) = (self.points[0], self.points[s + 1]);
        let p = e + (b - e) * (k as f32 / self.divisions as f32);
        match self.spokes.get(s) {
            Some(heights) => p.with_y(heights[k]),
            None => p,
        }
    }

    /// Its fan's triangles in the xz plane (heights as the fan's).
    pub(super) fn fan(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        let e = self.points[0];
        self.points[1..].windows(2).map(move |w| [e, w[0], w[1]])
    }

    /// Its outline at the height it's drawn at (the ground's, `cut`, follows it): from the
    /// first point out along the first spoke, round the arc, and back along the last.
    pub(super) fn outline(&self) -> Vec<Vec3> {
        let (n, last) = (self.divisions, self.points.len() - 2);
        let lift = Vec3::Y * self.kind.lift();
        let mut out: Vec<Vec3> = (0..=n).map(|k| self.spoke_point(0, k)).collect();
        out.extend((1..=last).map(|s| self.spoke_point(s, n)));
        out.extend((0..n).rev().map(|k| self.spoke_point(last, k)));
        out.iter().map(|p| *p + lift).collect()
    }

    /// Height and upward normal of its surface at `p`, if it's inside.
    pub(super) fn at(&self, p: Vec2) -> Option<(f32, Vec3)> {
        let e = self.points[0];
        for (t, w) in self.points[1..].windows(2).enumerate() {
            let (b, c) = (w[0], w[1]);
            let (eb, ec) = (b.xz() - e.xz(), c.xz() - e.xz());
            let det = eb.perp_dot(ec);
            if det.abs() < 1e-9 {
                continue;
            }
            let ep = p - e.xz();
            let (u, v) = (ep.perp_dot(ec) / det, eb.perp_dot(ep) / det);
            if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0 + 1e-4 {
                // Between the spokes `t` and `t + 1`, in the strip from division `k` out:
                // the quad's triangle the point is in.
                let n = self.divisions;
                let k = (((u + v) * n as f32).max(0.0) as usize).min(n - 1);
                let q = |s, k| self.spoke_point(s, k);
                let (a, b, c, d) = (q(t, k), q(t + 1, k), q(t + 1, k + 1), q(t, k + 1));
                // Split along a–c; the innermost strip is one triangle (a and b are the
                // first point).
                let side = (c.xz() - a.xz()).perp_dot(p - a.xz());
                let turn = (c.xz() - a.xz()).perp_dot(b.xz() - a.xz());
                let tri = if k > 0 && side * turn >= 0.0 {
                    [a, b, c]
                } else {
                    [a, c, d]
                };
                let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                if normal.y.abs() < 1e-6 {
                    continue;
                }
                let normal = if normal.y < 0.0 { -normal } else { normal };
                let h = tri[0].y
                    - (normal.x * (p.x - tri[0].x) + normal.z * (p.y - tri[0].z)) / normal.y;
                return Some((h, normal));
            }
        }
        None
    }
}

impl Terrain {
    /// Divides the corners' spokes (`CORNER_LATTICE` apart) and sets their heights to
    /// follow the roads: a point on a road is on its surface as the ribbons are drawn
    /// (blended where roads overlap), one off the roads blends the surfaces at the near
    /// roads' edges, weighted by how near each edge is. So a corner meets every road
    /// at its edge's height and runs smoothly between them; the ground beyond its arc
    /// joins it there (`cut`).
    pub(super) fn settle_corners(&mut self) {
        // Natively spread over the cores (a fifth of a second on one); the web has one.
        #[cfg(not(target_arch = "wasm32"))]
        let settled: Vec<(usize, Vec<Vec<f32>>)> = {
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            let share = self.corners.len().div_ceil(threads).max(1);
            let this = &*self;
            std::thread::scope(|scope| {
                let parts: Vec<_> = this
                    .corners
                    .chunks(share)
                    .map(|part| {
                        scope.spawn(move || {
                            part.iter()
                                .map(|corner| this.corner_spokes(corner))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                parts
                    .into_iter()
                    .flat_map(|part| part.join().expect("settling corners"))
                    .collect()
            })
        };
        #[cfg(target_arch = "wasm32")]
        let settled: Vec<(usize, Vec<Vec<f32>>)> = self
            .corners
            .iter()
            .map(|corner| self.corner_spokes(corner))
            .collect();
        for (corner, (n, spokes)) in self.corners.iter_mut().zip(settled) {
            corner.divisions = n;
            corner.spokes = spokes;
        }
    }

    fn corner_spokes(&self, corner: &Corner) -> (usize, Vec<Vec<f32>>) {
        let e = corner.points[0];
        let longest = corner.points[1..]
            .iter()
            .map(|p| p.xz().distance(e.xz()))
            .fold(0.0, f32::max);
        let n = ((longest / CORNER_LATTICE).ceil() as usize).clamp(1, 16);
        // The road segments near it: those it lies between, whose edges its arc meets.
        let (lo, hi) = corner
            .points
            .iter()
            .fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
                (lo.min(p.xz()), hi.max(p.xz()))
            });
        let mut near: Vec<(usize, usize)> = Vec::new();
        let (c0, c1) = (self.road_grid.cell(lo - 4.0), self.road_grid.cell(hi + 4.0));
        for cz in c0.1..=c1.1 {
            for cx in c0.0..=c1.0 {
                for (r, i) in self.road_grid.at(cx, cz) {
                    let (r, i) = (r as usize, i as usize);
                    let keep = self
                        .roads
                        .get(r)
                        .is_some_and(|road| road.for_cars() && !road.bridge);
                    if keep {
                        near.push((r, i));
                    }
                }
            }
        }
        near.sort_unstable();
        near.dedup();
        let roads_at = |p: Vec2| self.ground_and_roads(p.x, p.y, f32::NEG_INFINITY, false).1;
        let height = |p: Vec3| -> f32 {
            let q = p.xz();
            if let Some(h) = roads_at(q) {
                return h;
            }
            // Per road near: how far its edge is, and a point just inside it there.
            let mut edges: Vec<(usize, f32, Vec2)> = Vec::new();
            for &(r, i) in &near {
                let road = &self.roads[r];
                let (a, b) = (road.points[i], road.points[i + 1]);
                let length = a.distance(b).max(1e-6);
                let t = ((q - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                let centre = a.lerp(b, t);
                let off = centre.distance(q);
                let half = road.width_at(road.along[i] + t * length) / 2.0;
                let beyond = (off - half).max(0.0);
                let inside = centre + (q - centre).normalize_or_zero() * (half - 0.05).max(0.0);
                match edges.iter_mut().find(|e| e.0 == r) {
                    Some(e) if beyond < e.1 => *e = (r, beyond, inside),
                    Some(_) => {}
                    None => edges.push((r, beyond, inside)),
                }
            }
            // Their surfaces there, each weighted by how near: smooth between the roads,
            // and each one's own at its edge. (Those much farther than the nearest count
            // for next to nothing.)
            let nearest = edges.iter().map(|e| e.1).fold(f32::INFINITY, f32::min);
            let (mut sum, mut weights) = (0.0, 0.0);
            for (_, beyond, inside) in edges.into_iter().filter(|e| e.1 < nearest + 8.0) {
                if let Some(h) = roads_at(inside) {
                    let w = 1.0 / maths::powi(beyond + 0.05, 2);
                    sum += w * h;
                    weights += w;
                }
            }
            if weights > 0.0 { sum / weights } else { p.y }
        };
        // The first point is every spoke's first.
        let middle = height(e);
        let spokes = corner.points[1..]
            .iter()
            .map(|&b| {
                let mut heights = vec![middle];
                heights.extend((1..=n).map(|k| height(e + (b - e) * (k as f32 / n as f32))));
                heights
            })
            .collect();
        (n, spokes)
    }
}
