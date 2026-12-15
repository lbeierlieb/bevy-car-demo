//! The railway lines trains run on, as the bake chains them (`tools/bake/src/rails.rs`):
//! read here, run by `crate::rail`.

use super::*;

/// A line a train runs on: along the rails, end to end.
#[derive(Clone, Debug)]
pub struct RailLine {
    pub points: Vec<Vec2>,
    /// The bed's height under each point (m).
    pub heights: Vec<f32>,
    /// How far along each point is (m, from the first).
    pub along: Vec<f32>,
    /// Where the train stops, as distances along (m, in order).
    pub stops: Vec<f32>,
}

impl RailLine {
    pub fn new(points: Vec<Vec2>, heights: Vec<f32>, stops: Vec<f32>) -> Self {
        let mut along = vec![0.0];
        for pair in points.windows(2) {
            along.push(along[along.len() - 1] + pair[0].distance(pair[1]));
        }
        Self {
            points,
            heights,
            along,
            stops,
        }
    }

    /// Its length (m).
    pub fn length(&self) -> f32 {
        self.along[self.along.len() - 1]
    }

    /// The point `s` metres along (clamped to its ends), with the bed's height there, and
    /// the way it goes there (normalised, in the plane).
    pub fn at(&self, s: f32) -> (Vec3, Vec2) {
        let i = (self.along.partition_point(|&a| a <= s)).clamp(1, self.points.len() - 1) - 1;
        let (a, b) = (self.points[i], self.points[i + 1]);
        let length = (self.along[i + 1] - self.along[i]).max(1e-6);
        let t = ((s - self.along[i]) / length).clamp(0.0, 1.0);
        let p = a.lerp(b, t);
        let h = self.heights[i] + (self.heights[i + 1] - self.heights[i]) * t;
        (Vec3::new(p.x, h, p.y), (b - a).normalize_or(Vec2::X))
    }
}

/// Where a road for cars crosses a railway line on the level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelCrossing {
    /// How far along the line (m).
    pub along: f32,
    /// Where the two centrelines cross.
    pub at: Vec2,
    /// The road.
    pub road: usize,
}

/// A line's level crossings in order along it, from those each of its segments found
/// (`Terrain::segment_crossings`, in the segments' order): a road's two pieces meeting
/// on the line are one.
pub fn gather_crossings(found: &[Vec<LevelCrossing>]) -> Vec<LevelCrossing> {
    let mut all: Vec<LevelCrossing> = found.iter().flatten().copied().collect();
    all.sort_by(|a, b| a.along.total_cmp(&b.along));
    all.dedup_by(|b, a| b.along - a.along < 5.0);
    all
}

/// A road crossing a line this much above or below it doesn't meet it (a bridge) (m).
const LEVEL: f32 = 1.5;

impl Terrain {
    /// The roads for cars on the ground crossing `line` on the level, in order along it.
    pub fn level_crossings(&self, line: &RailLine) -> Vec<LevelCrossing> {
        let found: Vec<_> = (0..line.points.len().saturating_sub(1))
            .map(|k| self.segment_crossings(line, k))
            .collect();
        gather_crossings(&found)
    }

    /// Those crossing `line`'s segment `k` (from point `k` to the next), as found: what
    /// the road grid has at its ends (`gather_crossings` puts them in order).
    pub fn segment_crossings(&self, line: &RailLine, k: usize) -> Vec<LevelCrossing> {
        let mut found: Vec<LevelCrossing> = Vec::new();
        let (a, b) = (line.points[k], line.points[k + 1]);
        let mut near: Vec<(u32, u32)> = self.road_grid.near(a).collect();
        near.extend(self.road_grid.near(b));
        near.sort_unstable();
        near.dedup();
        for (r, i) in near {
            let (r, i) = (r as usize, i as usize);
            // (Past the roads: the corners.)
            let Some(road) = self.roads.get(r) else {
                continue;
            };
            if !road.for_cars() || road.bridge {
                continue;
            }
            let (c, d) = (road.points[i], road.points[i + 1]);
            let Some((t, u)) = crossing(a, b, c, d) else {
                continue;
            };
            let line_height = line.heights[k] + (line.heights[k + 1] - line.heights[k]) * t;
            let road_height = road.heights[i] + (road.heights[i + 1] - road.heights[i]) * u;
            if (line_height - road_height).abs() > LEVEL {
                continue;
            }
            let along = line.along[k] + t * (line.along[k + 1] - line.along[k]);
            found.push(LevelCrossing {
                along,
                at: a.lerp(b, t),
                road: r,
            });
        }
        found
    }

    /// Whether `p` is on a road for cars on the ground (where rails lie flush in it).
    pub fn on_road_for_cars(&self, p: Vec2) -> bool {
        self.road_grid.near(p).any(|(r, i)| {
            let Some(road) = self.roads.get(r as usize) else {
                return false;
            };
            if !road.for_cars() || road.bridge {
                return false;
            }
            let i = i as usize;
            let (a, b) = (road.points[i], road.points[i + 1]);
            let length = a.distance(b).max(1e-6);
            let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
            a.lerp(b, t).distance(p) <= road.width_at(road.along[i] + t * length) / 2.0
        })
    }
}

/// Where segments a–b and c–d cross, as the share of each, if they do.
fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)> {
    let (r, s) = (b - a, d - c);
    let denominator = r.perp_dot(s);
    if denominator.abs() < 1e-9 {
        return None;
    }
    let t = (c - a).perp_dot(s) / denominator;
    let u = (c - a).perp_dot(r) / denominator;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rails_lie_along_the_line_to_ebern() {
        // Gerach's line (Ebern–Bamberg, from the map's edge towards Ebern to the one
        // towards Bamberg): one line, its stops Rentweinsdorf, Manndorf, Reckendorf,
        // Baunach and Breitengüßbach, on beds of rails all along.
        let terrain = Terrain::baked();
        assert_eq!(terrain.rail_lines.len(), 1);
        let line = &terrain.rail_lines[0];
        assert!(
            (16_000.0..19_000.0).contains(&line.length()),
            "{}",
            line.length()
        );
        assert_eq!(line.stops.len(), 5, "{:?}", line.stops);
        let beds: Vec<&Road> = terrain.roads.iter().filter(|r| r.rail()).collect();
        assert!(beds.iter().all(|r| r.path && !r.for_cars()));
        let mut s = 0.0;
        while s < line.length() {
            let (p, _) = line.at(s);
            let on_bed = beds.iter().any(|road| {
                road.points.windows(2).any(|w| {
                    let (a, b) = (w[0], w[1]);
                    let t =
                        ((p.xz() - a).dot(b - a) / a.distance_squared(b).max(1e-6)).clamp(0.0, 1.0);
                    a.lerp(b, t).distance(p.xz()) < 0.1
                })
            });
            assert!(on_bed, "no rails at {} ({s} m along)", p.xz());
            // The bed drives as gravel where no road crosses it.
            if !terrain.on_road_for_cars(p.xz()) {
                let ground = terrain.ground(p.x, p.z, p.y + 0.5);
                assert!(
                    (ground.height - p.y).abs() < 0.3,
                    "{s}: {} {}",
                    ground.height,
                    p.y
                );
            }
            s += 25.0;
        }
        // Roads cross it on the level, Baunach's main road among them.
        let crossings = terrain.level_crossings(line);
        assert!(crossings.len() >= 12, "{crossings:?}");
        assert!(
            crossings
                .iter()
                .any(|c| c.at.distance(Vec2::new(658.0, 2503.0)) < 10.0),
            "{crossings:?}"
        );
    }
}
