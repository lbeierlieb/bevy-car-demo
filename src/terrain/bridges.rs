//! The bridges' structure: the slab under a deck and its parapets (`bridge_segment`), and
//! the piers under the foot bridges (`Pier`, `Terrain::piers`).

use super::*;

/// How far a bridge's slab reaches below its deck's edges (m).
pub const DECK_DEPTH: f32 = 0.9;
/// A bridge's parapets: their height above the deck and their thickness (m).
pub const PARAPET_HEIGHT: f32 = 0.9;
pub const PARAPET_WIDTH: f32 = 0.3;
const CONCRETE: [f32; 4] = [0.55, 0.54, 0.51, 1.0];

/// A foot bridge (a path's bridge) longer than this gets piers, at most this far apart
/// (m); road bridges have none.
pub const PIER_SPAN: f32 = 25.0;
/// A pier's thickness along its bridge (m)...
pub const PIER_THICKNESS: f32 = 0.6;
/// ...how much narrower than the deck it is on each side (m)...
const PIER_INSET: f32 = 0.2;
/// ...and how far it keeps off the roads, paths and waterways under it (m), moving along
/// the bridge to find room (a pier with none is left out).
const PIER_CLEAR: f32 = 1.0;

/// A pier under a foot bridge: a concrete box from below the ground to the slab's bottom.
#[derive(Clone, Debug)]
pub struct Pier {
    pub center: Vec2,
    /// Along the bridge (normalised).
    pub axis: Vec2,
    /// Half its size across the bridge.
    pub half_across: f32,
    pub bottom: f32,
    pub top: f32,
}

impl Pier {
    /// Its box, for collisions.
    pub fn solid(&self) -> crate::physics::collision::Upright {
        crate::physics::collision::Upright {
            center: self.center,
            half: Vec2::new(PIER_THICKNESS / 2.0, self.half_across),
            bottom: self.bottom,
            top: self.top,
            angle: self.axis.to_angle(),
        }
    }

    /// Its four sides into `mesh`.
    pub(super) fn mesh(&self, mesh: &mut FlatMesh) {
        let along = self.axis * PIER_THICKNESS / 2.0;
        let across = self.axis.perp() * self.half_across;
        let corners = [
            along + across,
            along - across,
            -along - across,
            -along + across,
        ]
        .map(|c| self.center + c);
        for k in 0..4 {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            let out = ((a + b) / 2.0 - self.center).extend(0.0).xzy();
            let (a0, a1) = (a.extend(self.bottom).xzy(), a.extend(self.top).xzy());
            let (b0, b1) = (b.extend(self.bottom).xzy(), b.extend(self.top).xzy());
            mesh.facing([a0, b0, a1], CONCRETE, out);
            mesh.facing([b0, b1, a1], CONCRETE, out);
        }
    }
}

impl Terrain {
    /// The piers under the foot bridges: one where each span would be longer than
    /// `PIER_SPAN`, evenly spaced, each moved along the bridge (by up to a third of a span)
    /// to keep `PIER_CLEAR` off what's under it.
    pub fn piers(&self) -> Vec<Pier> {
        (self.pier_places())
            .filter_map(|(r, k)| self.pier(r, k))
            .collect()
    }

    /// Where piers may stand, in order: (foot bridge, which of its inner span ends).
    pub(crate) fn pier_places(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let bridges = (self.roads.iter().enumerate())
            .filter(|(_, r)| r.bridge && r.path && r.kind != RoadKind::Water);
        bridges.flat_map(|(r, road)| {
            let total = road.along[road.along.len() - 1];
            let spans = (total / PIER_SPAN).ceil() as usize;
            (1..spans).map(move |k| (r, k))
        })
    }

    /// The pier at place (`r`, `k`) of `pier_places`, if there's room for it.
    pub(crate) fn pier(&self, r: usize, k: usize) -> Option<Pier> {
        let road = &self.roads[r];
        let total = road.along[road.along.len() - 1];
        let spans = (total / PIER_SPAN).ceil() as usize;
        let room = total / spans as f32 / 3.0;
        let want = total * k as f32 / spans as f32;
        let offsets = (0..=(room / 0.5) as usize)
            .flat_map(|j| [j as f32 * 0.5, -(j as f32) * 0.5])
            .skip(1);
        std::iter::once(0.0)
            .chain(offsets)
            .find_map(|s| self.pier_at(road, want + s))
    }

    /// A pier `s` metres along `road`, if there's room for it below.
    fn pier_at(&self, road: &Road, s: f32) -> Option<Pier> {
        let i = road
            .along
            .partition_point(|&a| a <= s)
            .clamp(1, road.points.len() - 1)
            - 1;
        let (a, b) = (road.points[i], road.points[i + 1]);
        let length = (road.along[i + 1] - road.along[i]).max(1e-6);
        let t = ((s - road.along[i]) / length).clamp(0.0, 1.0);
        let center = a.lerp(b, t);
        let axis = (b - a).normalize_or_zero();
        let width = road.width_at(s);
        let half_across = width / 2.0 - PIER_INSET;
        let mut bottom = f32::INFINITY;
        let steps = (half_across / 0.5).ceil() as i32;
        for u in -steps..=steps {
            for v in [-0.5, 0.0, 0.5] {
                let p = center
                    + axis.perp() * (u as f32 / steps.max(1) as f32 * half_across)
                    + axis * (v * PIER_THICKNESS);
                if self.road_clearance(p, PIER_CLEAR) < PIER_CLEAR {
                    return None;
                }
                bottom = bottom.min(self.sample(p.x, p.y).0);
            }
        }
        let height = road.heights[i] + (road.heights[i + 1] - road.heights[i]) * t;
        let top = height - road.crown * width / 2.0 - DECK_DEPTH;
        (top - bottom > 0.5).then_some(Pier {
            center,
            axis,
            half_across,
            bottom: bottom - 0.5,
            top,
        })
    }
}

/// One piece of a bridge between two rows across it: for each row the deck's left and
/// right edge with a horizontal vector pointing out of that edge, and whether the piece
/// starts or ends the bridge (which then gets an end face).
pub(super) fn bridge_segment(
    near: [(Vec3, Vec2); 2],
    far: [(Vec3, Vec2); 2],
    (start, end): (bool, bool),
    mesh: &mut FlatMesh,
) {
    let up = Vec3::Y;
    // Per side and row: deck edge, parapet's outer top, outer bottom, inner top.
    let corners = |(edge, out): (Vec3, Vec2)| {
        let out = out.normalize_or_zero().extend(0.0).xzy() * PARAPET_WIDTH;
        let outer = edge + out;
        [
            edge,
            outer + up * PARAPET_HEIGHT,
            outer - up * DECK_DEPTH,
            edge + up * PARAPET_HEIGHT,
        ]
    };
    let mut quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3, outward: Vec3| {
        mesh.facing([a, b, c], CONCRETE, outward);
        mesh.facing([b, d, c], CONCRETE, outward);
    };
    let sides = [0, 1].map(|k| (corners(near[k]), corners(far[k]), near[k].1));
    for &(n, f, out) in &sides {
        let out = out.extend(0.0).xzy();
        // Outer face, top, inner face.
        quad(n[2], n[1], f[2], f[1], out);
        quad(n[3], n[1], f[3], f[1], up);
        quad(n[0], n[3], f[0], f[3], -out);
    }
    // Underside, between the outer bottoms.
    let ((ln, lf, _), (rn, rf, _)) = (sides[0], sides[1]);
    quad(ln[2], rn[2], lf[2], rf[2], -up);
    // End faces: the slab under the deck.
    for (cap, (l, r), toward) in [
        (start, (ln, rn), lf[0] - ln[0]),
        (end, (lf, rf), ln[0] - lf[0]),
    ] {
        if cap {
            quad(l[2], r[2], l[0], r[0], -toward);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridges_carry_whats_on_them_and_let_roads_pass_under() {
        let terrain = Terrain::baked();
        let mut underpasses = 0;
        for road in terrain
            .roads
            .iter()
            .filter(|r| r.bridge && r.kind != RoadKind::Water)
        {
            for (i, (&p, &centre)) in road.points.iter().zip(&road.heights).enumerate() {
                let deck = terrain.ground(p.x, p.y, centre).height;
                assert!(
                    (deck - centre).abs() < 0.2,
                    "deck at {deck}, road at {centre}, {i} of {} at {p}, top {}, under {}",
                    road.points.len(),
                    terrain.ground(p.x, p.y, f32::INFINITY).height,
                    terrain.sample(p.x, p.y).0
                );
                let (under, _) = terrain.sample(p.x, p.y);
                // Well below, and a road there (where the terrain lies a little lower).
                if deck - under > 4.0 && under > terrain.land(p.x, p.y).0 + 0.02 {
                    underpasses += 1;
                    assert_eq!(terrain.ground(p.x, p.y, under + 0.3).height, under);
                    assert_eq!(terrain.ground(p.x, p.y, deck + 0.3).height, deck);
                }
            }
        }
        assert!(underpasses > 10, "{underpasses} points over roads");
    }

    #[test]
    fn the_terrain_stays_under_bridge_decks() {
        let terrain = Terrain::baked();
        for road in terrain
            .roads
            .iter()
            .filter(|r| r.bridge && r.kind != RoadKind::Water)
        {
            let n = road.points.len();
            // Not at the ends, where the approaches carry on.
            for i in 1..n - 1 {
                let p = road.points[i];
                let across = (road.points[i + 1] - road.points[i - 1]).normalize().perp();
                for u in [-0.45, -0.25, 0.0, 0.25, 0.45] {
                    let q = p + across * u * road.width;
                    let deck = road.heights[i] - road.crown * (u * road.width).abs();
                    let land = terrain.land(q.x, q.y).0;
                    assert!(
                        land < deck - 0.05,
                        "terrain {land} through a deck at {deck}, at {q}"
                    );
                }
            }
        }
    }

    #[test]
    fn no_barrier_stands_under_a_bridge() {
        // Bridges draw their own parapets: no barrier runs along one under its deck (and
        // parapets), nor stands across a road for cars under or beside one (away from its ends, where
        // the approaches' rails begin).
        let terrain = Terrain::baked();
        let bridges: Vec<&Road> = (terrain.roads.iter())
            .filter(|r| r.bridge && r.kind != RoadKind::Water)
            .collect();
        let on_road_for_cars = |p: Vec2| {
            terrain.road_grid.near(p).any(|(r, i)| {
                let road = &terrain.roads[r as usize];
                let (a, b) = (road.points[i as usize], road.points[i as usize + 1]);
                let t = ((p - a).dot(b - a) / a.distance_squared(b).max(1e-6)).clamp(0.0, 1.0);
                road.for_cars() && !road.bridge && a.lerp(b, t).distance(p) < road.width / 2.0
            })
        };
        let mut found = Vec::new();
        for fence in &terrain.fences {
            for w in fence.points.windows(2) {
                let heading = (w[1] - w[0]).normalize_or_zero();
                let steps = (w[0].distance(w[1]) / 0.5).ceil().max(1.0) as usize;
                for k in 0..steps {
                    let p = w[0].lerp(w[1], (k as f32 + 0.5) / steps as f32);
                    for road in &bridges {
                        // Inside the span only (not beyond its ends).
                        let n = road.points.len();
                        let under = road.points.windows(2).enumerate().find_map(|(i, s)| {
                            let along = s[1] - s[0];
                            let t = (p - s[0]).dot(along) / along.length_squared().max(1e-6);
                            let off = s[0].lerp(s[1], t.clamp(0.0, 1.0)).distance(p);
                            let at = road.along[i] + t * s[0].distance(s[1]);
                            ((0.0..=1.0).contains(&t) && at > 2.0 && at < road.along[n - 1] - 2.0)
                                .then_some((off, along.normalize_or_zero()))
                        });
                        let Some((off, along)) = under else { continue };
                        let half = road.width / 2.0;
                        if (off < half + PARAPET_WIDTH + 0.2 && along.dot(heading).abs() > 0.7)
                            || (off < half + 3.0 && on_road_for_cars(p))
                        {
                            found.push(p);
                        }
                    }
                }
            }
        }
        found.dedup_by(|a, b| a.distance(*b) < 5.0);
        assert!(found.is_empty(), "barriers under bridges at {found:?}");
    }

    #[test]
    fn foot_bridges_span_the_motorway() {
        // The foot bridges over the motorway (Gerach's Autobahn corridor), their decks
        // well above it and their piers off it.
        let terrain = Terrain::baked();
        let piers = terrain.piers();
        for at in [Vec2::new(8524.0, -5458.0), Vec2::new(2399.0, 4289.0)] {
            let bridge = (terrain.roads.iter())
                .find(|r| r.bridge && r.path && r.points.iter().any(|p| p.distance(at) < 15.0))
                .unwrap_or_else(|| panic!("no foot bridge at {at}"));
            let mut over = 0;
            for (i, &p) in bridge.points.iter().enumerate() {
                let below = terrain.ground(p.x, p.y, f32::NEG_INFINITY);
                let motorway = terrain.road_grid.near(p).any(|(r, _)| {
                    let road = &terrain.roads[r as usize];
                    road.class == RoadClass::Motorway && !road.bridge && terrain.under_road(p, 0.0)
                });
                if motorway {
                    over += 1;
                    let clearance = bridge.heights[i] - DECK_DEPTH - below.height;
                    assert!(clearance > 4.5, "{clearance} m over the motorway at {p}");
                }
            }
            assert!(
                over > 10,
                "the bridge at {at} crosses the motorway for {over} m"
            );
            let near: Vec<&Pier> = piers
                .iter()
                .filter(|p| p.center.distance(at) < 60.0)
                .collect();
            assert!(!near.is_empty(), "no piers under the bridge at {at}");
            for pier in near {
                assert!(terrain.road_clearance(pier.center, 2.0) >= 1.0, "{pier:?}");
                assert!(pier.top > pier.bottom + 1.0);
            }
        }
        // Solid: their boxes reach from below the ground to the slab.
        for pier in &piers {
            let solid = pier.solid();
            assert!(solid.bottom < solid.top && solid.half.x > 0.2 && solid.half.y > 0.5);
        }
    }
}
