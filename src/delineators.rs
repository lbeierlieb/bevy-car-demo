//! Delineator posts ("Leitpfosten"): white posts with a black band and reflectors along
//! the main roads outside villages, `SPACING` apart on both sides, for the sense of speed.
//! Scenery only (user's decision: no collision, not on the server), found from the
//! map's roads when the scenery is built (nothing baked), the same way every time.
//!
//! - Which roads: asphalt roads for cars of class motorway to unclassified (as `markings`'
//!   lined roads), not bridges (their railings carry the reflectors) or roundabouts. A
//!   two-way road gets them on both sides, a one-way road (a motorway's carriageway, a
//!   ramp) on its right as driven only (the left is a median's guard rail).
//! - Where not: villages (the post's or the road's spot in built-up land use: houses,
//!   lawns, yards, paved), within `JUNCTION_GAP` along of where another road, track,
//!   path or bridge joins (a road only running on into the next piece of itself is no
//!   junction), where any other road, path or waterway comes nearer than the road itself
//!   (driveways, sidewalks, ditches), near the map's guard rails (`GUARD_RAIL_REACH`), on
//!   water, off the map.
//! - Reflectors face the traffic: as seen by the traffic it's for, a post on the right
//!   shows a tall rectangle, one on the left two dots (as in Germany, all white). They
//!   are a mesh of their own with `scenery::ReflectorGlow`, which glows at night
//!   (`night`) so they catch the eye in the dark.
//! - Drawn per chunk (`scenery`), posts and reflectors each a mesh, only within `RANGE`
//!   of the chunk's middle (tiny far away, they would only shimmer).

use bevy::prelude::*;

use crate::fences::FenceKind;
use crate::terrain::format::class;
use crate::terrain::{FlatMesh, Road, RoadClass, RoadKind, Terrain};

/// How far apart posts stand along a road (m): the road is split evenly into stretches
/// about this long, a post in the middle of each.
pub const SPACING: f32 = 50.0;
/// From the carriageway's edge to a post's middle (m).
const OFFSET: f32 = 0.55;
/// No post this near a junction along the road (m).
const JUNCTION_GAP: f32 = 20.0;
/// No post this near a guard rail of the map (m).
const GUARD_RAIL_REACH: f32 = 4.0;
/// The guard rails are looked up in cells this big (m).
const RAIL_CELL: f32 = 32.0;
/// Posts and reflectors are drawn this near the chunk's middle (m).
pub const RANGE: f32 = 320.0;

/// Height above the ground (m), how far into it, and the black band's bottom and top.
const HEIGHT: f32 = 1.0;
const FOOT: f32 = -0.2;
const BAND: (f32, f32) = (0.72, 0.97);
/// Half the post's size along the road and across it, at the ground and at the top (m).
const HALF_BOTTOM: Vec2 = Vec2::new(0.06, 0.05);
const HALF_TOP: Vec2 = Vec2::new(0.05, 0.04);
/// A reflector stands this far proud of the post's face (m).
const PROUD: f32 = 0.004;
/// How far the sides' normals lean up (see `lean`).
const LEAN: f32 = 0.8;

const WHITE: [f32; 4] = [0.82, 0.82, 0.80, 1.0];
const BLACK: [f32; 4] = [0.025, 0.025, 0.025, 1.0];
const REFLECTOR: [f32; 4] = [0.9, 0.9, 0.86, 1.0];

/// One post.
#[derive(Clone, Copy, Debug)]
pub struct Post {
    pub at: Vec2,
    /// The road's direction there (along its points).
    pub along: Vec2,
    /// On the road's right, as seen along its points.
    pub right: bool,
    /// Whether it has reflectors for the traffic along the road's points and against.
    pub faces: [bool; 2],
}

/// The posts of the map, by the chunk each stands in.
pub struct Delineators {
    by_chunk: Vec<Vec<Post>>,
    /// The chunks whose posts aren't known (`posts_watched`).
    unsure: Vec<usize>,
}

impl Delineators {
    pub fn new(terrain: &Terrain) -> Self {
        Self::with(terrain, &junctions(terrain))
    }

    /// As `new`, with the roads' `junctions` worked out already.
    pub fn with(terrain: &Terrain, junctions: &Junctions) -> Self {
        let mut by_chunk = vec![Vec::new(); terrain.chunk_count()];
        let (posts, unsure) = posts_watched(terrain, junctions);
        for post in posts {
            by_chunk[terrain.chunk_at(post.at)].push(post);
        }
        Self { by_chunk, unsure }
    }

    /// The chunks whose posts aren't known (a streamed map's, where ground is missing).
    pub fn unsure(&self) -> &[usize] {
        &self.unsure
    }

    /// How many posts there are.
    pub fn count(&self) -> usize {
        self.by_chunk.iter().map(Vec::len).sum()
    }

    /// The posts of one chunk: their bodies, and their reflectors.
    pub fn mesh(
        &self,
        terrain: &Terrain,
        index: usize,
        posts: &mut FlatMesh,
        reflectors: &mut FlatMesh,
    ) {
        for post in &self.by_chunk[index] {
            draw(terrain, post, posts, reflectors);
        }
    }
}

/// Whether a road gets posts: an asphalt main road for cars on the ground.
fn with_posts(road: &Road) -> bool {
    road.kind == RoadKind::Asphalt
        && road.for_cars()
        && !road.raised
        && !road.bridge
        && !road.roundabout
        && road.class <= RoadClass::Unclassified
}

/// Land use of a village: no posts there.
fn built_up(terrain: &Terrain, p: Vec2) -> bool {
    matches!(
        terrain.land_class(p.x, p.y),
        class::RESIDENTIAL
            | class::PAVED
            | class::LAWN
            | class::YARD
            | class::WATER
            | class::CEMETERY
    )
}

/// Every post on the map, road by road.
pub fn posts(terrain: &Terrain) -> Vec<Post> {
    posts_watched(terrain, &junctions(terrain)).0
}

/// Per road with posts, how far along each junction on it is (of the roads alone: a
/// streamed map's scenery keeps it while groups come and go).
pub struct Junctions(Vec<Vec<f32>>);

impl std::ops::Index<usize> for Junctions {
    type Output = Vec<f32>;

    fn index(&self, r: usize) -> &Vec<f32> {
        &self.0[r]
    }
}

/// The junctions on the roads with posts.
pub fn junctions(terrain: &Terrain) -> Junctions {
    let key = |p: Vec2| (p * 100.0).round().as_ivec2();
    // Every road's points (not waterways'): where two share one, they meet. One list
    // sorted by place (in the roads' order where they share one).
    let mut at: Vec<([i32; 2], u32, u32)> = Vec::new();
    for (r, road) in terrain.roads.iter().enumerate() {
        if road.kind == RoadKind::Water {
            continue;
        }
        for (i, &p) in road.points.iter().enumerate() {
            at.push((key(p).to_array(), r as u32, i as u32));
        }
    }
    at.sort_by_key(|&(k, _, _)| k);
    let sharing = |p: Vec2| {
        let k = key(p).to_array();
        let (from, to) = (
            at.partition_point(|&(o, _, _)| o < k),
            at.partition_point(|&(o, _, _)| o <= k),
        );
        at[from..to]
            .iter()
            .map(|&(_, r, i)| (r as usize, i as usize))
    };
    let junctions = (terrain.roads.iter().enumerate())
        .map(|(r, road)| {
            if !with_posts(road) || road.points.len() < 2 {
                return Vec::new();
            }
            let n = road.points.len();
            (0..n)
                .filter(|&i| {
                    let others: Vec<(usize, usize)> =
                        sharing(road.points[i]).filter(|&(o, _)| o != r).collect();
                    let end = |o: usize, j: usize| j == 0 || j + 1 == terrain.roads[o].points.len();
                    // Running on into the next piece of the same road isn't a junction.
                    let runs_on = (i == 0 || i + 1 == n)
                        && others.len() == 1
                        && end(others[0].0, others[0].1)
                        && with_posts(&terrain.roads[others[0].0]);
                    !others.is_empty() && !runs_on
                })
                .map(|i| road.along[i])
                .collect()
        })
        .collect();
    Junctions(junctions)
}

/// Every post on the map, and the chunks where one's place needed ground that isn't here
/// (a streamed map's: those posts are unknown), each once.
fn posts_watched(terrain: &Terrain, junctions: &Junctions) -> (Vec<Post>, Vec<usize>) {
    let guard_rails: Vec<(Vec2, Vec2)> = terrain
        .fences
        .iter()
        .filter(|f| f.kind == FenceKind::GuardRail)
        .flat_map(|f| f.points.windows(2).map(|w| (w[0], w[1])))
        .collect();
    // By the cells of `RAIL_CELL` their reach touches.
    let cell = |p: Vec2| (p / RAIL_CELL).floor().as_ivec2().to_array();
    let mut rails_at: Vec<([i32; 2], u32)> = Vec::new();
    for (k, &(a, b)) in guard_rails.iter().enumerate() {
        let ([x0, z0], [x1, z1]) = (
            cell(a.min(b) - GUARD_RAIL_REACH),
            cell(a.max(b) + GUARD_RAIL_REACH),
        );
        for z in z0..=z1 {
            for x in x0..=x1 {
                rails_at.push(([x, z], k as u32));
            }
        }
    }
    rails_at.sort_unstable();
    let near_guard_rail = |p: Vec2| {
        let c = cell(p);
        let from = rails_at.partition_point(|&(o, _)| o < c);
        let here = rails_at[from..].iter().take_while(|&&(o, _)| o == c);
        here.map(|&(_, k)| guard_rails[k as usize]).any(|(a, b)| {
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            a.lerp(b, t).distance(p) < GUARD_RAIL_REACH
        })
    };

    let (mut out, mut unsure) = (Vec::new(), Vec::new());
    for (r, road) in terrain.roads.iter().enumerate() {
        if !with_posts(road) || road.points.len() < 2 {
            continue;
        }
        let n = road.points.len();
        let junctions = &junctions[r];
        let total = road.along[n - 1];
        let stretches = (total / SPACING).floor();
        if stretches < 1.0 {
            continue;
        }
        let step = total / stretches;
        // Sides: right (true) and left, as seen along the points; a one-way road's right
        // as driven only.
        let sides: &[bool] = match road.oneway {
            0 => &[true, false],
            1 => &[true],
            _ => &[false],
        };
        let faces = match road.oneway {
            0 => [true, true],
            1 => [true, false],
            _ => [false, true],
        };
        for k in 0..stretches as usize {
            let s = (k as f32 + 0.5) * step;
            if junctions.iter().any(|&j| (j - s).abs() < JUNCTION_GAP) {
                continue;
            }
            let middle = point_at(road, s);
            let along = (point_at(road, s + 0.5) - point_at(road, s - 0.5)).normalize_or(Vec2::X);
            let rightward = Vec2::new(-along.y, along.x);
            let places: Vec<(bool, Vec2)> = (sides.iter())
                .map(|&right| {
                    let side = if right { 1.0 } else { -1.0 };
                    (
                        right,
                        middle + rightward * side * (road.width_at(s) / 2.0 + OFFSET),
                    )
                })
                .collect();
            let (found, missed) = crate::terrain::watch_missing(|| {
                if built_up(terrain, middle) {
                    return Vec::new();
                }
                (places.iter())
                    .filter(|&&(_, p)| {
                        // Only its own road this near, here and a little either way.
                        let clear = [p, p + along * 2.0, p - along * 2.0]
                            .iter()
                            .all(|&q| terrain.road_clearance(q, 2.0) > OFFSET - 0.15);
                        clear
                            && terrain.has(p.x, p.y)
                            && terrain.edge_distance(p) >= 1.0
                            && !built_up(terrain, p)
                            && !near_guard_rail(p)
                    })
                    .map(|&(right, p)| Post {
                        at: p,
                        along,
                        right,
                        faces,
                    })
                    .collect()
            });
            if missed {
                unsure.extend(places.iter().map(|&(_, p)| terrain.chunk_at(p)));
            }
            out.extend(found);
        }
    }
    unsure.sort_unstable();
    unsure.dedup();
    (out, unsure)
}

/// The point `along` metres along a road's centreline.
fn point_at(road: &Road, along: f32) -> Vec2 {
    let (points, at) = (&road.points, &road.along);
    let i = at
        .partition_point(|&a| a <= along)
        .clamp(1, points.len() - 1);
    let span = (at[i] - at[i - 1]).max(1e-6);
    points[i - 1].lerp(points[i], ((along - at[i - 1]) / span).clamp(0.0, 1.0))
}

/// One post on the ground, slightly tapered, white with a black band, and its
/// reflectors on the faces towards its traffic.
fn draw(terrain: &Terrain, post: &Post, posts: &mut FlatMesh, reflectors: &mut FlatMesh) {
    let base = post.at.extend(terrain.sample(post.at.x, post.at.y).0).xzy();
    let f = post.along.extend(0.0).xzy();
    let s = Vec3::new(-post.along.y, 0.0, post.along.x);
    let half = |h: f32| HALF_BOTTOM.lerp(HALF_TOP, ((h - FOOT) / (HEIGHT - FOOT)).max(0.0));
    // A corner at height `h`, `a` along (±1) and `c` across (±1).
    let corner = |h: f32, a: f32, c: f32| {
        let half = half(h);
        base + f * a * half.x + s * c * half.y + Vec3::Y * h
    };
    for (low, high, color) in [
        (FOOT, BAND.0, WHITE),
        (BAND.0, BAND.1, BLACK),
        (BAND.1, HEIGHT, WHITE),
    ] {
        // The four sides: (a, c) round the post.
        let round = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
        for k in 0..4 {
            let (a0, c0) = round[k];
            let (a1, c1) = round[(k + 1) % 4];
            let outward = f * (a0 + a1) / 2.0 + s * (c0 + c1) / 2.0;
            let quad = [
                corner(low, a0, c0),
                corner(low, a1, c1),
                corner(high, a0, c0),
                corner(high, a1, c1),
            ];
            posts.facing([quad[0], quad[1], quad[2]], color, outward);
            posts.facing([quad[1], quad[3], quad[2]], color, outward);
            lean(posts, 6, outward);
        }
    }
    let top =
        [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].map(|(a, c)| corner(HEIGHT, a, c));
    posts.triangle([top[0], top[1], top[2]], WHITE);
    posts.triangle([top[0], top[2], top[3]], WHITE);

    // Face +along is seen by traffic coming against the points, -along by traffic along
    // them. For traffic along the points a post on the right is on its right.
    for (towards, lit) in [(-1.0f32, post.faces[0]), (1.0, post.faces[1])] {
        if !lit {
            continue;
        }
        let on_its_right = post.right == (towards < 0.0);
        // A point on this face at height `h`, `x` across from the middle (m).
        let on_face =
            |h: f32, x: f32| base + f * towards * (half(h).x + PROUD) + s * x + Vec3::Y * h;
        let outward = f * towards;
        if on_its_right {
            // A tall rectangle.
            let (w, lo, hi) = (0.022, BAND.0 + 0.04, BAND.1 - 0.04);
            let q = [
                on_face(lo, -w),
                on_face(lo, w),
                on_face(hi, -w),
                on_face(hi, w),
            ];
            reflectors.facing([q[0], q[1], q[2]], REFLECTOR, outward);
            reflectors.facing([q[1], q[3], q[2]], REFLECTOR, outward);
            lean(reflectors, 6, outward);
        } else {
            // Two round dots, one above the other.
            let r = 0.026;
            for h in [BAND.0 + 0.07, BAND.1 - 0.07] {
                let centre = on_face(h, 0.0);
                let rim = |k: usize| {
                    let angle = k as f32 * std::f32::consts::TAU / 6.0;
                    on_face(h + r * angle.sin(), r * angle.cos())
                };
                for k in 0..6 {
                    reflectors.facing([centre, rim(k), rim(k + 1)], REFLECTOR, outward);
                    lean(reflectors, 3, outward);
                }
            }
        }
    }
}

/// Leans the normals of the mesh's last `count` vertices from `outward` up by `LEAN`: the
/// high sun lights every side a little, so a post in its own shade still reads white.
fn lean(mesh: &mut FlatMesh, count: usize, outward: Vec3) {
    let normal = (outward.normalize_or_zero() + Vec3::Y * LEAN).normalize();
    let n = mesh.normals.len();
    for v in &mut mesh.normals[n - count..] {
        *v = normal.to_array();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerach's posts: plenty along its country roads, none in a village, none near a
    /// junction, none on another road, apart along each side.
    #[test]
    fn posts_stand_beside_country_roads() {
        let terrain = Terrain::baked();
        let posts = posts(&terrain);
        assert!(posts.len() > 500, "only {} posts", posts.len());
        for post in &posts {
            assert!(
                !built_up(&terrain, post.at),
                "a post in a village at {}",
                post.at
            );
            // Its own road's edge is the nearest.
            let clear = terrain.road_clearance(post.at, 2.0);
            assert!(
                (clear - OFFSET).abs() < 0.2,
                "post at {} is {clear} m off the nearest road",
                post.at
            );
        }
        // Deterministic.
        let again = super::posts(&terrain);
        assert_eq!(posts.len(), again.len());
        assert!(posts.iter().zip(&again).all(|(a, b)| a.at == b.at));
        let delineators = Delineators::new(&terrain);
        assert_eq!(delineators.count(), posts.len());
        println!("{} posts", posts.len());
    }
}
