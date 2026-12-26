//! Where to put a car: the `Spawn` the cars start at, how far in from the map's edge they
//! may be, and the spots on the roads for them (`Terrain::road_spawns`, the rescue's
//! `Terrain::drive_spot_along`, the shops' `Terrain::paved_road_near`, the road ahead
//! `Terrain::road_from`).

use super::*;
use crate::maths;

/// Where the cars start: they're placed on the nearest paved road, facing along it in the
/// direction closest to the heading. Not part of the map: the server says where (by
/// default in Gerach).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Spawn {
    /// Map point (x east, z south, m).
    pub at: Vec2,
    /// Compass degrees (0 north, 90 east); none faces the way with more road behind.
    pub heading: Option<f32>,
}

impl Spawn {
    /// In Gerach, facing south.
    pub const DEFAULT: Spawn = Spawn {
        at: Vec2::new(-2984.5, -2007.2),
        heading: Some(180.0),
    };

    /// Where to start on a map when nobody says: on Gerach (the repo's map), `DEFAULT`;
    /// on any other, the paved road nearest its centre.
    pub fn for_map(terrain: &Terrain) -> Spawn {
        match terrain.frame {
            Some(frame) if frame.center != GERACH_CENTER => Spawn {
                at: Vec2::ZERO,
                heading: None,
            },
            _ => Self::DEFAULT,
        }
    }

    /// The heading as a direction in the map frame (x east, z south).
    fn direction(&self) -> Option<Vec2> {
        let h = self.heading?.to_radians();
        Some(Vec2::new(maths::sin(h), -maths::cos(h)))
    }
}

impl Spawn {
    /// Reads "x z [heading]" (map metres, compass degrees; spaces or commas between).
    pub fn parse(text: &str) -> Result<Self, String> {
        let numbers: Vec<f32> = text
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().map_err(|_| format!("not a number: {s}")))
            .collect::<Result<_, _>>()?;
        if numbers.iter().any(|n| !n.is_finite()) {
            return Err(format!("not a point: {text}"));
        }
        match numbers[..] {
            [x, z] => Ok(Spawn {
                at: Vec2::new(x, z),
                heading: None,
            }),
            [x, z, heading] => Ok(Spawn {
                at: Vec2::new(x, z),
                heading: Some(heading),
            }),
            _ => Err(format!("x z [heading], not {text}")),
        }
    }
}

impl Default for Spawn {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Terrain {
    /// Whether (x, z) is inside the rescue line (`EDGE_RESCUE` in from the map's edge):
    /// where cars may be, trees grow and shots stand.
    pub fn inside(&self, x: f32, z: f32) -> bool {
        self.within(Vec2::new(x, z), EDGE_RESCUE)
    }

    /// Whether `p` is more than `margin` in from the map's edge (`edge_distance`; a
    /// margin under `grid::LOOK` chunks).
    pub fn within(&self, p: Vec2, margin: f32) -> bool {
        self.edge_distance(p) > margin
    }

    /// Whether `p` is inside the edge barricades' line and `SET_DOWN_IN` more: where a car
    /// may be set down on the road.
    pub fn set_down_inside(&self, p: Vec2) -> bool {
        self.within(p, EDGE_BARRICADES + SET_DOWN_IN)
    }

    /// `count` spots on the paved road nearest the spawn point, `spacing` metres apart, as
    /// (position in xz, yaw facing along the road). The first is the closest point on the
    /// road to the spawn point, facing in the road direction closest to the spawn heading;
    /// the others line up behind it, as far as the road goes (the first is always there). On
    /// a one-way road they face its legal way. By any road for cars if none of the paved
    /// ones is wide enough; none only on a map without roads.
    pub fn road_spawns(&self, spawn: &Spawn, count: usize, spacing: f32) -> Vec<(Vec2, f32)> {
        // None on a map without roads (the web's placeholder, `empty`).
        let Some((road, i, start)) = (self.closest_set_down(spawn.at, |r| {
            r.for_cars() && r.kind.paved() && r.width >= 5.0
        }))
        .or_else(|| self.closest_set_down(spawn.at, Road::for_cars)) else {
            return Vec::new();
        };
        // Face along the spawn heading; without one, so there's more road behind.
        let n = road.points.len();
        let forward = match spawn.direction() {
            _ if road.oneway != 0 => road.oneway > 0,
            None => i >= n / 2,
            Some(heading) => (road.points[i + 1] - road.points[i]).dot(heading) >= 0.0,
        };
        // Walk backwards from the start; the cars face the other way.
        let behind: Vec<Vec2> = if forward {
            road.points[..=i].iter().rev().copied().collect()
        } else {
            road.points[i + 1..].to_vec()
        };
        let mut points = vec![start];
        points.extend(behind);
        points.dedup();
        let mut spawns = Vec::new();
        let mut next = 0.0;
        let mut travelled = 0.0;
        for pair in points.windows(2) {
            let length = pair[0].distance(pair[1]);
            while spawns.len() < count && next <= travelled + length {
                let along = pair[0].lerp(pair[1], (next - travelled) / length);
                let facing = (pair[0] - pair[1]) / length;
                spawns.push((along, maths::atan2(-facing.x, -facing.y)));
                next += spacing;
            }
            travelled += length;
        }
        if spawns.is_empty() && count > 0 {
            // Nothing of the road behind: at its end.
            let along = (road.points[i + 1] - road.points[i]).normalize_or(Vec2::NEG_Y);
            let facing = if forward { along } else { -along };
            spawns.push((start, maths::atan2(-facing.x, -facing.y)));
        }
        spawns
    }

    /// A spot on the drivable road closest to `p` (inside the edge barricades), as (position in xz,
    /// yaw facing along the road in the direction closest to `heading`, on a one-way road
    /// its legal way): in the right-hand lane where the traffic has a lane each way, on the
    /// motorway's carriageways on the hard shoulder (or the merge or exit lane in its place,
    /// `Layout::shoulder_place`), on other one-way roads in the legal way's through lane
    /// (`lanes::oneway_through`: the rightmost, the middle with one lane), else in the
    /// middle. Where R sets a car down.
    pub fn drive_spot(&self, p: Vec2, heading: Vec2) -> Option<(Vec2, f32)> {
        self.drive_spot_along(p, heading, 0.0)
    }

    /// Like `drive_spot`, but `shift` metres along that road from the point nearest to `p`
    /// (towards its last point if positive, its first if negative; the other way if it
    /// ends before, else to its end), so a car stuck on a road isn't put back where it was.
    pub fn drive_spot_along(&self, p: Vec2, heading: Vec2, shift: f32) -> Option<(Vec2, f32)> {
        let (road, i, point) = self.closest_set_down(p, Road::for_cars)?;
        let (i, point) = match walk_along(&road.points, i, point, shift) {
            // The road ends before: the other way instead.
            Err(_) => walk_along(&road.points, i, point, -shift).unwrap_or_else(|end| end),
            Ok(moved) => moved,
        };
        if !self.set_down_inside(point) {
            return if shift == 0.0 {
                None
            } else {
                self.drive_spot_along(p, heading, 0.0)
            };
        }
        let along = (road.points[i + 1] - road.points[i]).normalize_or(Vec2::NEG_Y);
        let facing = match road.oneway {
            0 if along.dot(heading) < 0.0 => -along,
            0 => along,
            way => f32::from(way) * along,
        };
        let at = road.along[i] + point.distance(road.points[i]);
        if road.shoulder
            && let Some(r) = self.roads.iter().position(|o| std::ptr::eq(o, road))
            && let Some(place) = crate::lanes::Layouts::one(self, r).shoulder_place(road, at)
        {
            // (Right of the centreline as seen along the points.)
            let right = Vec2::new(-along.y, along.x);
            return Some((point + place * right, maths::atan2(-facing.x, -facing.y)));
        }
        let right = Vec2::new(-facing.y, facing.x);
        let lane = (crate::lanes::oneway_through(road, road.width))
            .or_else(|| crate::traffic::network::lane_offset(road.width))
            .unwrap_or(0.0);
        Some((point + lane * right, maths::atan2(-facing.x, -facing.y)))
    }

    /// The point on a paved road nearest to `p`, the road's direction there (on a one-way
    /// road its legal way) and its width.
    pub fn paved_road_near(&self, p: Vec2) -> Option<(Vec2, Vec2, f32)> {
        let (road, i, point) = self.closest_set_down(p, |r| r.for_cars() && r.kind.paved())?;
        let along = (road.points[i + 1] - road.points[i]).normalize_or(Vec2::NEG_Y)
            * if road.oneway < 0 { -1.0 } else { 1.0 };
        Some((point, along, road.width))
    }

    /// The way along the roads (not streams) from `p`, about `length` metres: from the
    /// road near `p` (within `ROAD_FROM_NEAR` of the nearest) that runs most nearly along
    /// `heading` (a little nearer counting as much as a little straighter), the way of it nearer `heading`, and at its end on along the road meeting
    /// it there that goes on straightest (none turning more than 45°: it stops there). Its
    /// points (about a metre apart, `p`'s point on the road first) with the road's width
    /// at each.
    pub fn road_from(&self, p: Vec2, heading: Vec2, length: f32) -> Vec<(Vec2, f32)> {
        const ROAD_FROM_NEAR: f32 = 4.0;
        // (Per metre off `p`, against running along `heading`.)
        const ROAD_FROM_OFF: f32 = 0.15;
        const MEET: f32 = 1.5;
        let heading = heading.normalize_or(Vec2::NEG_Y);
        let on = |r: &Road, i: usize| {
            let (a, b) = (r.points[i], r.points[i + 1]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
            (a.lerp(b, t), t)
        };
        let segments = || {
            (self.roads.iter().enumerate())
                .filter(|(_, r)| r.for_cars() && r.points.len() >= 2)
                .flat_map(|(k, r)| (0..r.points.len() - 1).map(move |i| (k, i)))
        };
        let Some(nearest) = segments()
            .map(|(k, i)| on(&self.roads[k], i).0.distance(p))
            .min_by(f32::total_cmp)
        else {
            return Vec::new();
        };
        let Some((mut k, i)) = segments()
            .filter(|&(k, i)| on(&self.roads[k], i).0.distance(p) <= nearest + ROAD_FROM_NEAR)
            .max_by(|&(k, i), &(l, j)| {
                // Running along `heading`, and near (of one road, its segment at `p`).
                let score = |r: &Road, i: usize| {
                    let along = (r.points[i + 1] - r.points[i]).normalize_or_zero();
                    along.dot(heading).abs() - ROAD_FROM_OFF * on(r, i).0.distance(p)
                };
                score(&self.roads[k], i).total_cmp(&score(&self.roads[l], j))
            })
        else {
            return Vec::new();
        };
        let road = &self.roads[k];
        let (start, t) = on(road, i);
        let mut forward = (road.points[i + 1] - road.points[i]).dot(heading) >= 0.0;
        let width = road.width_at(road.along[i] + t * (road.along[i + 1] - road.along[i]));
        let mut way = vec![(start, width)];
        let mut walked = 0.0;
        // The points of road `k` from point `from` on, the way it's walked.
        let mut from = if forward { i + 1 } else { i };
        // (Hops from road to road, at most: a ring of roads shorter than `length` ends.)
        for _ in 0..64 {
            let road = &self.roads[k];
            let n = road.points.len();
            let indices: Vec<usize> = if forward {
                (from..n).collect()
            } else {
                (0..=from).rev().collect()
            };
            for j in indices {
                let point = road.points[j];
                let last = way.last().unwrap().0;
                walked += last.distance(point);
                if last.distance(point) > 1e-3 {
                    way.push((point, road.width_at(road.along[j])));
                }
                if walked >= length {
                    return way;
                }
            }
            // At its end: on along the road meeting it there that goes on straightest.
            let end = way.last().unwrap().0;
            let came = (end - way[way.len().saturating_sub(2)].0).normalize_or(heading);
            let next = (self.roads.iter().enumerate())
                .filter(|&(l, r)| l != k && r.for_cars() && r.points.len() >= 2)
                .flat_map(|(l, r)| {
                    let n = r.points.len();
                    [
                        (l, true, r.points[0], r.points[1]),
                        (l, false, r.points[n - 1], r.points[n - 2]),
                    ]
                })
                .filter(|&(_, _, at, _)| at.distance(end) < MEET)
                .map(|(l, fwd, at, then)| (l, fwd, (then - at).normalize_or_zero().dot(came)))
                .filter(|&(.., straight)| straight > std::f32::consts::FRAC_1_SQRT_2)
                .max_by(|a, b| a.2.total_cmp(&b.2));
            let Some((l, fwd, _)) = next else {
                return way;
            };
            k = l;
            forward = fwd;
            let n = self.roads[k].points.len();
            from = if forward { 1 } else { n - 2 };
        }
        way
    }

    /// The point closest to `p` on the roads that pass `keep`, inside the rescue line:
    /// (road, segment start index, point).
    pub fn closest_on_road(
        &self,
        p: Vec2,
        keep: impl Fn(&Road) -> bool,
    ) -> Option<(&Road, usize, Vec2)> {
        self.closest_where(p, keep, |point| self.inside(point.x, point.y))
    }

    /// The same, where a car may be set down (`set_down_inside`).
    fn closest_set_down(
        &self,
        p: Vec2,
        keep: impl Fn(&Road) -> bool,
    ) -> Option<(&Road, usize, Vec2)> {
        self.closest_where(p, keep, |point| self.set_down_inside(point))
    }

    /// The first of the nearest points `inside` on the roads kept (in the roads' order).
    /// `inside` is asked only of a point nearer than the best so far (it can be dear: the
    /// edge barricades' line, `within`): the same answer as asking every point, the map's
    /// tens of thousands of segments in a few ms less each.
    fn closest_where(
        &self,
        p: Vec2,
        keep: impl Fn(&Road) -> bool,
        inside: impl Fn(Vec2) -> bool,
    ) -> Option<(&Road, usize, Vec2)> {
        let mut best: Option<(&Road, usize, Vec2, f32)> = None;
        for r in self.roads.iter().filter(|r| keep(r)) {
            for (i, pair) in r.points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                let point = a.lerp(b, t);
                let distance = point.distance(p);
                let nearer = best.is_none_or(|(.., most)| distance.total_cmp(&most).is_lt());
                if nearer && inside(point) {
                    best = Some((r, i, point, distance));
                }
            }
        }
        best.map(|(r, i, point, _)| (r, i, point))
    }
}

/// From `point` on the segment starting at `points[i]`, `shift` metres along the line
/// (towards its last point if positive): the segment and point there, or `Err` with its
/// end if it ends before.
fn walk_along(
    points: &[Vec2],
    mut i: usize,
    mut point: Vec2,
    shift: f32,
) -> Result<(usize, Vec2), (usize, Vec2)> {
    let mut left = shift.abs();
    while left > 0.0 {
        let to = if shift > 0.0 {
            points[i + 1]
        } else {
            points[i]
        };
        let gap = point.distance(to);
        if gap >= left {
            return Ok((i, point.move_towards(to, left)));
        }
        left -= gap;
        point = to;
        if shift > 0.0 && i + 2 < points.len() {
            i += 1;
        } else if shift < 0.0 && i > 0 {
            i -= 1;
        } else {
            return Err((i, point));
        }
    }
    Ok((i, point))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `closest_where` asks `inside` only of points nearer than the best so far: the same
    /// road, segment and point as filtering every point and taking the first nearest, all
    /// over Gerach (in and beyond its edge) and for the paved roads alone.
    #[test]
    fn the_closest_road_point_is_as_by_every_point() {
        let terrain = Terrain::baked();
        let every = |p: Vec2, keep: &dyn Fn(&Road) -> bool| {
            (terrain.roads.iter().enumerate())
                .filter(|(_, r)| keep(r))
                .flat_map(|(k, r)| {
                    r.points.windows(2).enumerate().map(move |(i, pair)| {
                        let (a, b) = (pair[0], pair[1]);
                        let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6))
                            .clamp(0.0, 1.0);
                        (k, i, a.lerp(b, t))
                    })
                })
                .filter(|(_, _, point)| terrain.set_down_inside(*point))
                .min_by(|a, b| a.2.distance(p).total_cmp(&b.2.distance(p)))
        };
        let index = |road: &Road| (terrain.roads.iter()).position(|r| std::ptr::eq(r, road));
        let (lo, hi) = terrain.bounds();
        let mut tried = 0;
        for i in 0..=12 {
            for j in 0..=12 {
                let p = lo + (hi - lo) * Vec2::new(i as f32, j as f32) / 12.0;
                let p = p + (p - (lo + hi) / 2.0) * 0.05;
                for keep in [
                    &(|r: &Road| r.for_cars()) as &dyn Fn(&Road) -> bool,
                    &|r: &Road| r.for_cars() && r.kind.paved(),
                ] {
                    let fast = (terrain.closest_set_down(p, keep))
                        .map(|(road, i, point)| (index(road).unwrap(), i, point));
                    assert_eq!(fast, every(p, keep), "at {p}");
                    tried += 1;
                }
            }
        }
        assert_eq!(tried, 2 * 13 * 13);
    }

    #[test]
    fn spawns_are_read_from_text() {
        assert_eq!(
            Spawn::parse("-2984.5 -2007.2 180"),
            Ok(Spawn {
                at: Vec2::new(-2984.5, -2007.2),
                heading: Some(180.0)
            })
        );
        assert_eq!(Spawn::parse("10,-20").map(|s| s.heading), Ok(None));
        assert!(Spawn::parse("10").is_err());
        assert!(Spawn::parse("10 x").is_err());
        assert!(Spawn::parse("1 2 3 4").is_err());
        assert!(Spawn::parse("NaN 2").is_err());
    }

    #[test]
    fn spawns_lie_on_a_road() {
        let terrain = Terrain::baked();
        let spawn = Spawn::DEFAULT;
        let spawns = terrain.road_spawns(&spawn, 3, 9.0);
        assert_eq!(spawns.len(), 3);
        assert!(spawns[0].0.distance(spawns[2].0) > 10.0);
        // At the spawn point (Gerach), facing along the spawn heading.
        assert!(spawns[0].0.distance(spawn.at) < 30.0);
        for (p, yaw) in &spawns {
            let facing = Vec2::new(-maths::sin(*yaw), -maths::cos(*yaw));
            assert!(
                facing.dot(spawn.direction().unwrap()) > 0.5,
                "facing {facing} at {p}"
            );
        }
    }

    #[test]
    fn drive_spots_lie_on_a_road_facing_the_heading() {
        let terrain = Terrain::baked();
        let on_road = |p: Vec2| {
            terrain.roads.iter().any(|road| {
                road.kind != RoadKind::Water
                    && road.points.windows(2).any(|pair| {
                        let (a, b) = (pair[0], pair[1]);
                        let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                        a.lerp(b, t).distance(p) < road.width / 2.0
                    })
            })
        };
        for &(x, z) in &[(0.0, 0.0), (1500.0, -2000.0), (-3000.0, 2500.0)] {
            for heading in [Vec2::X, Vec2::NEG_Y] {
                let (spot, yaw) = terrain.drive_spot(Vec2::new(x, z), heading).unwrap();
                assert!(on_road(spot), "{spot} isn't on a road");
                assert!(terrain.inside(spot.x, spot.y));
                let facing = Vec2::new(-maths::sin(yaw), -maths::cos(yaw));
                assert!(
                    facing.dot(heading) >= 0.0,
                    "facing {facing}, heading {heading}"
                );
            }
        }
    }

    #[test]
    fn drive_spots_move_along_the_road() {
        let terrain = Terrain::baked();
        let p = Vec2::new(1500.0, -2000.0);
        let (spot, _) = terrain.drive_spot(p, Vec2::X).unwrap();
        for shift in [-25.0, -8.0, 8.0, 25.0] {
            let (moved, _) = terrain.drive_spot_along(p, Vec2::X, shift).unwrap();
            let apart = moved.distance(spot);
            assert!(
                apart > 0.5 * shift.abs() && apart < shift.abs() + 0.5,
                "{shift} m along the road is {apart} m away"
            );
            // Still on that road: the nearest spot from there is itself.
            let (again, _) = terrain.drive_spot(moved, Vec2::X).unwrap();
            assert!(again.distance(moved) < 0.1, "{moved} isn't in the lane");
        }
    }

    /// There's a place by the road where nothing of it lies behind (its first point,
    /// facing on), and on a map whose only roads aren't paved; facing along the road.
    #[test]
    fn a_road_has_a_spawn_at_its_end_too() {
        let facing = |yaw: f32| Vec2::new(-maths::sin(yaw), -maths::cos(yaw));
        let mut terrain = Terrain::flat_road(0.0);
        for (points, oneway, way) in [
            (vec![Vec2::ZERO, Vec2::new(0.0, -50.0)], 1, Vec2::NEG_Y),
            (vec![Vec2::new(0.0, -50.0), Vec2::ZERO], -1, Vec2::NEG_Y),
        ] {
            terrain.roads[0].points = points;
            terrain.roads[0].oneway = oneway;
            let spawn = Spawn {
                at: Vec2::new(0.0, 20.0),
                heading: None,
            };
            let spawns = terrain.road_spawns(&spawn, 1, 0.0);
            assert_eq!(spawns.len(), 1, "oneway {oneway}");
            assert_eq!(spawns[0].0, Vec2::ZERO);
            assert!(facing(spawns[0].1).distance(way) < 1e-3);
        }
        terrain.roads[0].kind = RoadKind::Gravel;
        assert_eq!(terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0).len(), 1);
    }
}
