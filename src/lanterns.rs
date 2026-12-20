//! Street lanterns along the village roads (the bake's `lanterns.rs` places them; see
//! "Plots" in `src/editor/CLAUDE.md`): a pole with an arm over the road and a lamp head,
//! drawn with the other objects of their chunk (the head in the glowing mesh: it lights
//! up at night by `Darkness`, as windows do), and solid: the pole a box in the obstacle
//! grid (`solid`), on the server and in the game alike.
//!
//! At night a pool of `POOL` shadowless spot lights (`LanternLightsPlugin`, the game
//! only) shines down from the lanterns nearest the camera: each fades out towards the
//! distance of the next lantern not lit (`FADE`), so a light moving to another lantern
//! is dark when it moves and nothing pops.

use bevy::camera::primitives::Frustum;
use bevy::prelude::*;

use crate::grade::Darkness;
use crate::physics::collision::Upright;
use crate::terrain::{FlatMesh, List, Terrain};
use crate::things::{beam, cuboid, ring};

/// A street lantern: its pole's foot and the way its arm reaches (radians from +x
/// towards +z, over the road).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lantern {
    pub at: Vec2,
    pub angle: f32,
    /// On a house's wall: a bracket at its foot's place on the wall, no pole (nothing
    /// solid of its own).
    pub wall: bool,
}

/// The pole's half side as a solid box (the bake's `POLE`), its height, the arm's reach.
pub const POLE: f32 = 0.15;
const HEIGHT: f32 = 5.5;
const ARM: f32 = 1.2;

impl Lantern {
    fn ground(&self, terrain: &Terrain) -> f32 {
        terrain.sample(self.at.x, self.at.y).0
    }

    /// Where its light is: under the lamp head.
    pub fn head(&self, terrain: &Terrain) -> Vec3 {
        let p = self.at + Vec2::from_angle(self.angle) * ARM;
        Vec3::new(p.x, self.ground(terrain) + HEIGHT - 0.25, p.y)
    }
}

/// A lantern's pole for collisions.
pub fn solid(terrain: &Terrain, lantern: &Lantern) -> Upright {
    let ground = lantern.ground(terrain);
    Upright {
        center: lantern.at,
        half: Vec2::splat(POLE),
        bottom: ground - 0.5,
        top: ground + HEIGHT,
        angle: lantern.angle,
    }
}

/// The lanterns, by the chunk each one's pole is in.
pub struct Lanterns {
    by_chunk: Vec<Vec<usize>>,
}

const POLE_COLOR: [f32; 4] = [0.28, 0.30, 0.31, 1.0];
const GLASS: [f32; 4] = [1.0, 0.92, 0.75, 1.0];

impl Lanterns {
    pub fn new(terrain: &Terrain) -> Self {
        let mut by_chunk = vec![Vec::new(); terrain.chunk_count()];
        for (i, lantern) in terrain.lanterns.iter().enumerate() {
            by_chunk[terrain.chunk_at(lantern.at)].push(i);
        }
        Self { by_chunk }
    }

    /// The lanterns of one chunk: poles and housings into `objects`, the lamps' glass into
    /// `lit` (the glowing mesh).
    pub fn mesh(
        &self,
        terrain: &Terrain,
        index: usize,
        objects: &mut FlatMesh,
        lit: &mut FlatMesh,
    ) {
        for &i in &self.by_chunk[index] {
            let lantern = &terrain.lanterns[i];
            let ground = lantern.ground(terrain);
            let base = Vec3::new(lantern.at.x, ground, lantern.at.y);
            let arm = Vec2::from_angle(lantern.angle);
            if lantern.wall {
                // A bracket: a strut up from the wall to the arm.
                let foot = base + Vec3::Y * (HEIGHT - 0.8);
                let tip = base + Vec3::new(arm.x, 0.0, arm.y) * (ARM * 0.6) + Vec3::Y * HEIGHT;
                beam(objects, foot, tip, 0.035, POLE_COLOR);
            } else {
                ring(objects, base, 0.07, -0.3, HEIGHT, 6, POLE_COLOR);
            }
            let top = base + Vec3::Y * HEIGHT;
            let end = top + Vec3::new(arm.x, 0.0, arm.y) * ARM;
            beam(objects, top - Vec3::Y * 0.1, end, 0.04, POLE_COLOR);
            let head = Vec3::new(end.x, ground, end.z);
            cuboid(
                objects,
                head,
                arm,
                Vec2::new(0.3, 0.14),
                HEIGHT - 0.05,
                HEIGHT + 0.08,
                POLE_COLOR,
            );
            cuboid(
                lit,
                head,
                arm,
                Vec2::new(0.26, 0.11),
                HEIGHT - 0.14,
                HEIGHT - 0.05,
                GLASS,
            );
        }
    }
}

/// How many lanterns are lit by real lights at once, how far from the camera at most
/// (m), and the share of the distance to the first lantern not lit over which a light
/// fades out. With fewer, or lanterns behind counted as near as those ahead, the
/// lights ahead come on (fade in) within a few seconds' drive through a village, where
/// they're seen to.
const POOL: usize = 16;
const REACH: f32 = 150.0;
const FADE: f32 = 0.35;
/// How much farther a lantern straight behind the camera counts (times its distance,
/// added; none to the side): one behind lights little of the view.
const BEHIND: f32 = 2.0;
/// A lantern's light: its intensity at full night (lm), its range (m) and beam.
const LIGHT: f32 = 5_000_000.0;
const RANGE: f32 = 28.0;
const BEAM: (f32, f32) = (0.9, 1.35);

/// The lanterns to light seen from `eye` looking along `ahead` (on the ground, a unit
/// vector or zero): the `POOL` nearest within `REACH`, those behind counting farther
/// (`BEHIND`), each with how bright (1 near, fading to 0 at the distance of the next one
/// not lit, so a light moving from one lantern to another is dark when it moves).
pub fn nearest(lanterns: &[Lantern], eye: Vec2, ahead: Vec2) -> Vec<(usize, f32)> {
    let mut lit = Vec::new();
    nearest_into(lanterns, eye, ahead, &mut Vec::new(), &mut lit);
    lit
}

/// `nearest`'s into `lit`, in place of what was in it; `near` is room for the way there
/// (both kept by the caller).
fn nearest_into(
    lanterns: &[Lantern],
    eye: Vec2,
    ahead: Vec2,
    near: &mut Vec<(f32, usize)>,
    lit: &mut Vec<(usize, f32)>,
) {
    near.clear();
    near.extend(
        (lanterns.iter().enumerate())
            .map(|(i, l)| {
                let to = l.at - eye;
                let back = (-to.normalize_or_zero().dot(ahead)).max(0.0);
                (to.length() * (1.0 + BEHIND * back), i)
            })
            .filter(|&(d, _)| d < REACH),
    );
    if near.len() > POOL + 1 {
        near.select_nth_unstable_by(POOL, |a, b| a.0.total_cmp(&b.0));
        near.truncate(POOL + 1);
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cut = near.get(POOL).map_or(REACH, |n| n.0);
    lit.clear();
    lit.extend(
        (near.iter().take(POOL)).map(|&(d, i)| (i, ((cut - d) / (cut * FADE)).clamp(0.0, 1.0))),
    );
}

/// `light_nearest`'s lists, kept from frame to frame (their room reused).
#[derive(Default)]
struct Lighting {
    near: Vec<(f32, usize)>,
    lit: Vec<(usize, f32)>,
    wanted: Vec<usize>,
    free: Vec<usize>,
}

/// The pool of lights over the lanterns nearest the camera, at night only.
pub struct LanternLightsPlugin;

impl Plugin for LanternLightsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_pool).add_systems(
            PostUpdate,
            light_nearest.before(TransformSystems::Propagate),
        );
    }
}

/// How much farther than its range a light still counts as reaching into the view (m):
/// the camera's frustum is last frame's, and it may have turned since.
const VIEW_MARGIN: f32 = 10.0;

/// Whether a light under a lantern's head at `head` can light anything in `frustum`.
fn reaches(frustum: &Frustum, head: Vec3) -> bool {
    let reach = bevy::camera::primitives::Sphere {
        center: head.into(),
        radius: RANGE + VIEW_MARGIN,
    };
    frustum.intersects_sphere(&reach, true)
}

/// One of the pool's lights, and the lantern it's over (by its place in the whole map's
/// list, `Terrain::id`: a streamed map's list changes as groups come and go).
#[derive(Component)]
pub struct StreetLight(Option<usize>);

fn spawn_pool(mut commands: Commands) {
    if std::env::var_os("CAR_SIM_NO_STREET_LIGHTS").is_some() {
        return;
    }
    for _ in 0..POOL {
        commands.spawn((
            StreetLight(None),
            SpotLight {
                intensity: 0.0,
                range: RANGE,
                inner_angle: BEAM.0,
                outer_angle: BEAM.1,
                shadow_maps_enabled: false,
                color: Color::srgb(1.0, 0.85, 0.65),
                ..default()
            },
            Transform::default(),
            Visibility::Hidden,
        ));
    }
}

/// Moves the pool's lights to the lanterns nearest the camera and sets how bright each
/// is: by the night's darkness and faded with the distance.
fn light_nearest(
    terrain: Res<Terrain>,
    darkness: Res<Darkness>,
    cameras: Query<(&GlobalTransform, Option<&Frustum>), crate::mirrors::MainView>,
    mut lights: Query<(
        &mut StreetLight,
        &mut SpotLight,
        &mut Transform,
        &mut Visibility,
    )>,
    mut lists: Local<Lighting>,
) {
    let (dark, eye, ahead, frustum) = match cameras.iter().next() {
        Some((camera, frustum)) if darkness.0 > 0.02 => (
            darkness.0,
            camera.translation(),
            camera.forward().xz().normalize_or_zero(),
            frustum,
        ),
        _ => {
            for (mut light, _, _, mut visibility) in &mut lights {
                light.0 = None;
                visibility.set_if_neq(Visibility::Hidden);
            }
            return;
        }
    };
    let id = |i: usize| terrain.id(List::Lanterns, i);
    let Lighting {
        near,
        lit,
        wanted,
        free,
    } = &mut *lists;
    nearest_into(&terrain.lanterns, eye.xz(), ahead, near, lit);
    for (i, _) in lit.iter_mut() {
        *i = id(*i);
    }
    wanted.clear();
    wanted.extend(lit.iter().map(|&(i, _)| i));
    // Lights keep their lanterns while wanted; the others take the lanterns left.
    free.clear();
    free.extend(
        (wanted.iter())
            .filter(|&&i| !lights.iter().any(|(l, ..)| l.0 == Some(i)))
            .copied(),
    );
    for (mut light, mut spot, mut transform, mut visibility) in &mut lights {
        if light.0.is_some_and(|i| !wanted.contains(&i)) {
            light.0 = None;
        }
        if light.0.is_none() {
            light.0 = free.pop();
        }
        let Some(i) = light.0 else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let Some(lantern) = terrain
            .place_of(List::Lanterns, i)
            .map(|k| &terrain.lanterns[k])
        else {
            light.0 = None;
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let fade = lit.iter().find(|l| l.0 == i).map_or(0.0, |l| l.1);
        let head = lantern.head(&terrain);
        // A light faded out, or whose reach is all out of view, is hidden: bevy then
        // leaves it out of the lights it clusters, as a light at no intensity is not.
        if fade <= 0.0 || frustum.is_some_and(|f| !reaches(f, head)) {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let intensity = LIGHT * dark * fade;
        if spot.intensity != intensity {
            spot.intensity = intensity;
        }
        transform.set_if_neq(
            Transform::from_translation(head)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        );
        visibility.set_if_neq(Visibility::Visible);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pool lights the nearest lanterns, and the farthest of them fades out as the
    /// next comes as near: a light moving over is dark. Those behind the camera count
    /// farther: more of the pool lights the way ahead.
    #[test]
    fn the_nearest_lanterns_are_lit_fading_with_distance() {
        let lanterns: Vec<Lantern> = (0..40)
            .map(|k| Lantern {
                at: Vec2::new(k as f32 * 8.0, 0.0),
                angle: 0.0,
                wall: false,
            })
            .collect();
        let lit = nearest(&lanterns, Vec2::new(0.0, 5.0), Vec2::X);
        assert_eq!(lit.len(), POOL);
        assert_eq!(lit[0], (0, 1.0));
        assert!(lit.iter().all(|&(i, _)| i < POOL));
        // Where the last lit and the first not lit are as far, the last is dark.
        let lit = nearest(&lanterns, Vec2::new(64.0, 0.0), Vec2::ZERO);
        let last = lit.iter().map(|l| l.1).fold(1.0, f32::min);
        assert!(last < 0.05, "{lit:?}");
        // Looking along the row from its middle: 64 m ahead lit, 64 m behind not.
        let lit = nearest(&lanterns, Vec2::new(160.0, 0.0), Vec2::X);
        let ahead = lit.iter().filter(|l| l.0 > 20).count();
        assert!(ahead > POOL * 2 / 3, "{lit:?}");
        assert!(lit.iter().any(|l| l.0 == 28 && l.1 > 0.5), "{lit:?}");
        assert!(lit.iter().all(|l| l.0 != 12), "{lit:?}");
    }

    /// Along village streets (houses near on a side, built-up land beside), the lanterns
    /// stand about 50 m apart at most: a point of the street between two (within twice
    /// `NEAR` before and after) with none within `NEAR` (half that and the way across) is
    /// in a longer gap; under half a percent of the points are, in stretches of 15 m at
    /// most (a gap of 80 m: where houses, drives and gates leave no room). Near
    /// junctions, bridges, races' grids and checkpoints and the map's edge none may stand.
    #[test]
    fn village_streets_are_lit_every_fifty_metres() {
        use crate::terrain::RoadClass;
        use crate::terrain::format::class;
        const NEAR: f32 = 30.0;
        const JUNCTION: f32 = 25.0;
        let terrain = Terrain::baked();
        let cell = |p: Vec2| (p / 32.0).floor().as_ivec2();
        let around =
            |c: IVec2| (-1..=1).flat_map(move |x| (-1..=1).map(move |z| c + IVec2::new(x, z)));
        let mut lanterns: std::collections::HashMap<IVec2, Vec<Vec2>> = Default::default();
        for l in &terrain.lanterns {
            lanterns.entry(cell(l.at)).or_default().push(l.at);
        }
        let mut houses: std::collections::HashMap<IVec2, Vec<Vec2>> = Default::default();
        for b in &terrain.buildings {
            let m = b.outline.iter().copied().sum::<Vec2>() / b.outline.len() as f32;
            houses.entry(cell(m)).or_default().push(m);
        }
        // Points along the roads for cars, with their road; bridges' points.
        let streets = |r: &crate::terrain::Road| {
            r.for_cars()
                && !r.raised
                && (RoadClass::Primary..=RoadClass::LivingStreet).contains(&r.class)
        };
        let mut roads: std::collections::HashMap<IVec2, Vec<(usize, Vec2)>> = Default::default();
        let mut bridges: std::collections::HashMap<IVec2, Vec<Vec2>> = Default::default();
        for (k, road) in terrain.roads.iter().enumerate() {
            for w in road.points.windows(2) {
                let steps = (w[0].distance(w[1]) / 4.0).ceil().max(1.0) as usize;
                for i in 0..=steps {
                    let p = w[0].lerp(w[1], i as f32 / steps as f32);
                    if road.bridge {
                        bridges.entry(cell(p)).or_default().push(p);
                    } else if road.for_cars() && !road.raised {
                        roads.entry(cell(p)).or_default().push((k, p));
                    }
                }
            }
        }
        // The races' grid spots, checkpoints and drag strips' starts (as the bake reads
        // them: `country::race_points`).
        let races: Vec<Vec2> = (include_str!("../assets/events.cfg").lines())
            .filter_map(|line| {
                let words: Vec<&str> = line.split('#').next()?.split_whitespace().collect();
                let at =
                    |w: &[&str]| Some(Vec2::new(w.first()?.parse().ok()?, w.get(1)?.parse().ok()?));
                match words.as_slice() {
                    ["grid" | "strip", rest @ ..] => at(rest),
                    [x, z] => at(&[x, z]),
                    _ => None,
                }
            })
            .collect();
        let (mut checked, mut dark) = (0, Vec::new());
        // The longest stretch of a street in a gap (m) and where it ends.
        let mut longest = (0.0f32, Vec2::ZERO);
        for (k, road) in terrain
            .roads
            .iter()
            .enumerate()
            .filter(|(_, r)| streets(r) && !r.bridge)
        {
            let mut run: Option<(Vec2, f32)> = None;
            for w in road.points.windows(2) {
                let steps = (w[0].distance(w[1]) / 5.0).ceil().max(1.0) as usize;
                for i in 0..steps {
                    let p = w[0].lerp(w[1], i as f32 / steps as f32);
                    let near = |map: &std::collections::HashMap<IVec2, Vec<Vec2>>, reach: f32| {
                        around(cell(p))
                            .flat_map(|c| map.get(&c).into_iter().flatten())
                            .any(|q| q.distance(p) < reach)
                    };
                    let houses_near = around(cell(p))
                        .flat_map(|c| houses.get(&c).into_iter().flatten())
                        .filter(|q| q.distance(p) < 35.0)
                        .count();
                    let side = (w[1] - w[0]).normalize_or_zero().perp() * (road.width / 2.0 + 10.0);
                    let built = [p + side, p - side].iter().any(|q| {
                        matches!(
                            terrain.land_class(q.x, q.y),
                            class::RESIDENTIAL | class::LAWN | class::YARD
                        )
                    });
                    let junction = around(cell(p))
                        .flat_map(|c| roads.get(&c).into_iter().flatten())
                        .any(|&(r, q)| {
                            r != k && !terrain.roads[r].raised && q.distance(p) < JUNCTION && {
                                // (A road running on as another way is no junction.)
                                !road.runs_into.iter().flatten().any(|&(o, _)| o == r)
                                    && !terrain.roads[r]
                                        .runs_into
                                        .iter()
                                        .flatten()
                                        .any(|&(o, _)| o == k)
                            }
                        });
                    if houses_near < 3
                        || !built
                        || junction
                        || near(&bridges, 30.0)
                        || races.iter().any(|q| q.distance(p) < 20.0)
                        || !terrain.within(p, crate::terrain::EDGE_BARRICADES + 50.0)
                    {
                        continue;
                    }
                    checked += 1;
                    // In a gap: lanterns on the street before and after, none near.
                    let way = (w[1] - w[0]).normalize_or_zero();
                    let (mut before, mut after) = (false, false);
                    for q in (-3..=3)
                        .flat_map(|x| (-3..=3).map(move |z| cell(p) + IVec2::new(x, z)))
                        .flat_map(|c| lanterns.get(&c).into_iter().flatten())
                        .filter(|q| q.distance(p) < 2.0 * NEAR)
                    {
                        before |= (*q - p).dot(way) < 0.0;
                        after |= (*q - p).dot(way) > 0.0;
                    }
                    if before && after && !near(&lanterns, NEAR) {
                        dark.push(p);
                        let length = run.map_or(0.0, |(q, l)| l + q.distance(p));
                        run = Some((p, length));
                        if length > longest.0 {
                            longest = (length, p);
                        }
                    } else {
                        run = None;
                    }
                }
            }
        }
        println!(
            "{checked} points along village streets, {} with no lantern within {NEAR} m: {:?}",
            dark.len(),
            &dark[..dark.len().min(20)]
        );
        println!(
            "the longest stretch in a gap: {:.0} m to {}",
            longest.0, longest.1
        );
        assert!(checked > 5000, "{checked} points");
        // (A few short stretches where houses, drives and gates leave no room.)
        assert!(dark.len() * 200 < checked, "{} points dark", dark.len());
        assert!(
            longest.0 <= 15.0,
            "a gap {:.0} m longer than 50 m",
            longest.0
        );
    }

    /// Gerach's lanterns stand off the roads (beyond `OFF_ROAD`, for the AI drivers'
    /// lines), clear of drives, paths, gates, houses and fences, apart from each other,
    /// in villages, and their poles are obstacles.
    #[test]
    fn gerachs_lanterns_stand_clear_and_are_solid() {
        let terrain = Terrain::baked();
        assert!(
            terrain.lanterns.len() > 1000,
            "{} lanterns",
            terrain.lanterns.len()
        );
        let obstacles = crate::obstacles::build(&terrain);
        // `OFF_ROAD` off every road for cars' edge (the AI drivers' lines).
        let cell = |p: Vec2| (p / 16.0).floor().as_ivec2();
        // Houses' middles, in every cell within 64 m of theirs.
        let mut houses: std::collections::HashMap<IVec2, Vec<Vec2>> = Default::default();
        for b in &terrain.buildings {
            let m = b.outline.iter().copied().sum::<Vec2>() / b.outline.len() as f32;
            let c = cell(m);
            for x in c.x - 4..=c.x + 4 {
                for z in c.y - 4..=c.y + 4 {
                    houses.entry(IVec2::new(x, z)).or_default().push(m);
                }
            }
        }
        // (Poles: a lantern on a wall is no obstacle.)
        let mut cells: std::collections::HashMap<IVec2, Vec<Vec2>> = Default::default();
        for l in terrain.lanterns.iter().filter(|l| !l.wall) {
            cells.entry(cell(l.at)).or_default().push(l.at);
        }
        for road in terrain.roads.iter().filter(|r| r.for_cars() && !r.bridge) {
            for (i, w) in road.points.windows(2).enumerate() {
                let half = road
                    .width_at(road.along[i])
                    .max(road.width_at(road.along[i + 1]))
                    / 2.0;
                let (lo, hi) = (cell(w[0].min(w[1]) - 4.0), cell(w[0].max(w[1]) + 4.0));
                for x in lo.x..=hi.x {
                    for z in lo.y..=hi.y {
                        for &p in cells.get(&IVec2::new(x, z)).into_iter().flatten() {
                            let t = ((p - w[0]).dot(w[1] - w[0])
                                / w[0].distance_squared(w[1]).max(1e-9))
                            .clamp(0.0, 1.0);
                            let off = w[0].lerp(w[1], t).distance(p) - half;
                            assert!(off > 1.75, "a lantern at {p} {off} m off a road's edge");
                        }
                    }
                }
            }
        }
        for (i, l) in terrain.lanterns.iter().enumerate() {
            let p = l.at;
            // (Behind a sidewalk, half a metre off its edge; on a wall wherever the wall is.)
            let clear = terrain.road_clearance(p, 2.0);
            assert!(
                l.wall || clear > 0.6,
                "a lantern at {p} {clear} m off a road or sidewalk"
            );
            assert!(terrain.drive_at(p).is_none());
            for d in terrain.drives.iter().filter(|d| d.mouth.distance(p) < 20.0) {
                assert!(d.mouth.distance(p) > 2.5, "a lantern at {p} by a drive");
            }
            for g in &terrain.gates {
                assert!(g.distance(p) > 2.5, "a lantern at {p} by a gate");
            }
            let village = (houses.get(&cell(p)).into_iter().flatten())
                .filter(|h| h.distance(p) < 60.0)
                .count()
                >= 1;
            assert!(
                village,
                "a lantern at {p} out of the built-up land (no building near)"
            );
            for other in &terrain.lanterns[i + 1..] {
                assert!(
                    other.at.distance(p) > 19.0,
                    "lanterns at {p} and {}",
                    other.at
                );
            }
            assert!(
                l.wall
                    || obstacles
                        .near(p, 0.5)
                        .any(|b| b.center == p && b.half == Vec2::splat(POLE)),
                "a lantern at {p} not solid"
            );
        }
    }
}
