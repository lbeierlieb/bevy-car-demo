//! `Terrain::ground` as it was before its lookups were made quicker (the segments passed
//! over at once, the waves summed without a branch): the tests hold the quicker one to
//! it, to the bit.

use super::*;

impl Terrain {
    /// `ground_and_roads` as it was.
    pub(super) fn ground_and_roads_before(
        &self,
        x: f32,
        z: f32,
        y: f32,
        surface: bool,
    ) -> (Ground, Option<f32>) {
        let p = Vec2::new(x, z);
        // Per road covering it or within `JOIN_REACH` of it, the segment it reaches
        // furthest over the point with: (road, how far inside its edge, segment, how far
        // along it).
        let mut reach: [(usize, f32, usize, f32); 12] = [(usize::MAX, 0.0, 0, 0.0); 12];
        let mut count = 0;
        let mut water = false;
        // The highest raised strip (sidewalk) covering it: height, slope, kind.
        let mut raised: Option<(f32, Vec2, RoadKind)> = None;
        let mut corner = None;
        for (r, i) in self.road_grid.near(p) {
            let (r, i) = (r as usize, i as usize);
            let Some(road) = self.roads.get(r) else {
                let c = &self.corners[r - self.roads.len()];
                if corner.is_none() {
                    corner = c.at(p).map(|(height, normal)| Ground {
                        height,
                        normal,
                        surface: c.kind.surface(),
                    });
                }
                continue;
            };
            let (a, b) = (road.points[i], road.points[i + 1]);
            let length = a.distance(b).max(1e-6);
            let along = (b - a) / length;
            let t = ((p - a).dot(along) / length).clamp(0.0, 1.0);
            let off = a.lerp(b, t).distance(p);
            let s = road.along[i] + t * length;
            let margin = road.width_at(s) / 2.0 - off;
            if margin <= -JOIN_REACH || (margin < 0.0 && road.meets.is_empty()) {
                continue;
            }
            if road.kind == RoadKind::Water {
                water |= margin >= 0.0;
                continue;
            }
            if road.raised {
                // A sidewalk's own ground where it covers the point (the highest of any),
                // its kerb bevelled.
                if margin >= 0.0 {
                    let rise = (road.heights[i + 1] - road.heights[i]) / length;
                    let mut height = road.heights[i] + rise * t * length;
                    let right = (p - a).dot(along.perp());
                    let mut slope = along * rise;
                    if road.kerbed && right < 0.0 {
                        let into = road.width_at(s) / 2.0 + right;
                        if into < KERB_BEVEL {
                            height -= KERB_BEVEL - into;
                            slope += along.perp();
                        }
                    }
                    if raised.is_none_or(|(h, _, _)| height > h) {
                        raised = Some((height, slope, road.kind));
                    }
                }
                continue;
            }
            match reach[..count].iter_mut().find(|c| c.0 == r) {
                Some(entry) if entry.1 >= margin => {}
                Some(entry) => *entry = (r, margin, i, t),
                None if count < 12 => {
                    reach[count] = (r, margin, i, t);
                    count += 1;
                }
                None => {}
            }
        }
        // Each one's height there with its relief, and fade towards its ends: (road, how
        // far inside its edge, fade, height, slope as d height / d (x, z)).
        let mut near: [(usize, f32, f32, f32, Vec2); 12] =
            [(usize::MAX, 0.0, 0.0, 0.0, Vec2::ZERO); 12];
        for (entry, &(r, margin, i, t)) in near.iter_mut().zip(&reach[..count]) {
            let road = &self.roads[r];
            let (a, b) = (road.points[i], road.points[i + 1]);
            let length = a.distance(b).max(1e-6);
            let along = (b - a) / length;
            let off = a.lerp(b, t).distance(p);
            let s = road.along[i] + t * length;
            let lying = road.lying(i, t);
            let (fade, crown) = (lying.share, road.crown * lying.crown);
            let side = along.perp();
            let right = (p - a).dot(side);
            let rise = (road.heights[i + 1] - road.heights[i]) / length;
            let (bump, tilt) = road.relief_before(s, right, margin.max(0.0));
            let height =
                road.heights[i] + rise * t * length + lying.bank * right - crown * off + bump;
            let slope =
                along * (rise + tilt.x) + side * (tilt.y + lying.bank - crown * right.signum());
            *entry = (r, margin, fade, height, slope);
        }
        let near = &near[..count];
        // Each road's weight: how far inside its edge; near a road it meets, as if both
        // edges were `JOIN_REACH` further out, each scaled by how near the other's and
        // its own edge are (so at the point where the two edges part, they're even).
        let mut covering: [(usize, f32, f32, Vec2, bool); 12] =
            [(usize::MAX, 0.0, 0.0, Vec2::ZERO, false); 12];
        let mut count = 0;
        for &(r, margin, fade, height, slope) in near {
            let road = &self.roads[r];
            let nearness = |margin: f32| smoothstep((margin + JOIN_REACH) / JOIN_REACH);
            let joined = near
                .iter()
                .filter(|o| road.meets.binary_search(&(o.0 as u32)).is_ok())
                .map(|o| nearness(o.1))
                .fold(0.0, f32::max);
            let own = if margin >= 0.0 { margin.max(1e-3) } else { 0.0 };
            let weight = own.max(joined * nearness(margin) * (margin + JOIN_REACH)) * fade;
            if weight > 0.0 {
                covering[count] = (r, weight, height, slope, margin >= 0.0);
                count += 1;
            }
        }
        // On a road only where one covers the point.
        let on = |bridges: bool| {
            near.iter()
                .any(|c| c.1 >= 0.0 && self.roads[c.0].bridge == bridges)
        };
        let covering = &covering[..count];
        // The roads on the ground, and the bridges, each blended among themselves (or all
        // together: `None`).
        let blend = |bridges: Option<bool>| {
            let layer = || {
                covering
                    .iter()
                    .filter(move |c| bridges.is_none_or(|b| self.roads[c.0].bridge == b))
            };
            let total: f32 = layer().map(|c| c.1).sum();
            // The surface is the one drawn: the best road covering the point.
            let main = layer()
                .filter(|c| c.4)
                .reduce(|a, b| {
                    if outranks(&self.roads, b.0, a.0) {
                        b
                    } else {
                        a
                    }
                })
                .or_else(|| layer().max_by(|a, b| a.1.total_cmp(&b.1)))?;
            let slope = layer().map(|c| c.1 * c.3).sum::<Vec2>() / total;
            Some(Ground {
                height: layer().map(|c| c.1 * c.2).sum::<f32>() / total,
                normal: Vec3::new(-slope.x, 1.0, -slope.y).normalize(),
                surface: (reach.iter().find(|c| c.0 == main.0))
                    .map_or(self.roads[main.0].kind, |c| self.roads[main.0].kind_at(c.2))
                    .surface(),
            })
        };
        let blended = blend(Some(false)).filter(|_| on(false));
        let mut roads = blended;
        // A sidewalk wins where it's above the roads (its lowered kerbs stand 2 cm up).
        if let Some((height, slope, kind)) = raised
            && roads.is_none_or(|r| height >= r.height - 0.01)
        {
            roads = Some(Ground {
                height,
                normal: Vec3::new(-slope.x, 1.0, -slope.y).normalize(),
                surface: kind.surface(),
            });
        }
        let below = roads.or(corner).unwrap_or_else(|| {
            let (height, normal) = self.land(x, z);
            let surface = if !surface {
                Surface::default()
            } else if water {
                Surface::Water
            } else if let Some(lot) = self.lot_at(p) {
                lot.kind.surface()
            } else if let Some(paving) = self.drive_paving(p) {
                paving
            } else if let Some(patch) = self.patch_at(p) {
                patch.drives_as()
            } else {
                self.land_surface_at(x, z)
            };
            Ground {
                height,
                normal,
                surface,
            }
        });
        let ground = match blend(Some(true)).filter(|_| on(true)) {
            // Level with the roads on the ground (where they meet a bridge's end): one.
            Some(deck) if (deck.height - below.height).abs() < LEVEL_REACH / 2.0 => {
                blend(None).unwrap()
            }
            Some(deck) if deck.height <= y + LEVEL_REACH && deck.height > below.height => deck,
            _ => below,
        };
        (ground, blended.map(|r| r.height))
    }
}
