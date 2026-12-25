//! Parked cars: on some houses' drives (`Terrain::drives`) and in some farm yards, never
//! on a road, path, sidewalk or parking lot. Where they stand is a pure function of the map (`spots`), and which car stands
//! there of the map and the catalogue (`ParkedCars`), so the server and every game work
//! them out alike and nothing is sent. They are static obstacles in the terrain's grid
//! (`Obstacles::with_parked`): every car runs into one as into a house, on the server
//! and in a player's prediction alike, and nothing moves it. The game draws those near
//! the camera (`ShowParkedPlugin`): a factory car in a factory paint, engine off, lamps
//! dark.
//!
//! On a streamed map (the web game's, `terrain::stream`) the spots are its layer's (the
//! whole map's, worked out by `Terrain::split` as here), and the cars stand only where
//! their ground is here, made again whenever groups come or go (`Terrain::revision`):
//! each as on the whole map, so as the server's.
//!
//! Each spot is decided by `+ - * /`, square roots and comparisons only, so a native
//! server and a web game place the same cars (the obstacles it checks against carry
//! angles, a rounding's difference that matters only to a spot exactly at a margin).

use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use super::TrafficCar;
use crate::buildings::BuildingKind;
use crate::catalogue::{Current, Shared};
use crate::looks::{Looks, Motion};
use crate::physics::collision::{Obstacles, Upright};
use crate::terrain::format::class;
pub use crate::terrain::format::parked::FARM_SHARE;
use crate::terrain::format::parked::{hash, mix, share};
use crate::terrain::stream::{ByGroup, Following, to_redo};
use crate::terrain::{Drive, Terrain};

/// The share of houses with a drive that have a car on it (a guess, to confirm with the
/// user; farm buildings: `FARM_SHARE`).
pub const HOUSE_SHARE: f32 = 0.5;
/// The room a spot keeps for a car (m): any parked car fits in it.
pub const SLOT_LENGTH: f32 = 5.0;
pub const SLOT_WIDTH: f32 = 2.1;
/// A spot keeps this far off the edge of any road, track, path, sidewalk or waterway
/// (m, under `road_clearance`'s 2 m reach): as the gardens' fences, which the AI
/// drivers' lines keep clear of.
const ROAD_GAP: f32 = 1.9;
/// ...this far off a parking lot (m)...
const LOT_GAP: f32 = 3.0;
/// ...this far off any obstacle (a house, a fence, a trunk) and bush (m)...
const OBSTACLE_GAP: f32 = 0.4;
const PLANT_GAP: f32 = 0.6;
/// ...and this far in from the edge barricades (m).
const EDGE_GAP: f32 = 10.0;
/// The ground under a spot rises at most this much across it (m).
const MOST_RISE: f32 = 0.5;
/// Beside a farm building: this far off its wall (m), the car's front end this far out
/// past its front.
const BESIDE: f32 = 0.8;
const OUT_FRONT: f32 = 1.0;
/// In front of a farm building: this far off its wall (m).
const IN_FRONT: f32 = 1.0;
/// The share of cars that stand nose in (towards the house or the drive's end), the
/// others nose out.
const NOSE_IN: f32 = 0.7;
/// The game draws the parked cars this near the camera (m), and takes them away past
/// `HIDE`.
const SHOW: f32 = 250.0;
const HIDE: f32 = 300.0;

/// Where a parked car stands: the middle of its slot (`SLOT_LENGTH` by `SLOT_WIDTH`)
/// and which way its nose points (unit), with a hash for what stands there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: Vec2,
    pub forward: Vec2,
    pub hash: u64,
}

/// A parked car: what it is (catalogue chassis and paint), where its body is (its
/// design origin on the ground midway between the axles, turned as the ground under its
/// wheels), and its box as an obstacle.
#[derive(Clone, Debug)]
pub struct ParkedCar {
    pub chassis: usize,
    pub paint: usize,
    pub position: Vec3,
    pub rotation: Quat,
    pub solid: Upright,
}

/// The parked cars on the map with the catalogue there is (none without one), put into
/// the terrain's obstacles by `park`.
#[derive(Resource, Default)]
pub struct ParkedCars {
    /// The map's fingerprint the spots are of, and the catalogue's the cars are of.
    map: Option<u64>,
    catalogue: Option<u64>,
    spots: Arc<Vec<Spot>>,
    /// The groups each spot's car may stand on, and what of the map's groups the cars
    /// follow (a streamed map's: `terrain::stream::to_redo`).
    by_group: ByGroup,
    following: Following,
    /// Each spot's car (none if none parks there, or its ground isn't all here).
    at: Vec<Option<ParkedCar>>,
    /// The cars parked, in their spots' order, and each one's spot.
    pub cars: Vec<ParkedCar>,
    spot_of: Vec<usize>,
    /// Counts up whenever every car may have changed (another map or catalogue).
    generation: u64,
}

/// The parked cars in the terrain's obstacles, on the server and in the game alike.
pub struct ParkedPlugin;

impl Plugin for ParkedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ParkedCars>()
            .add_systems(PreUpdate, park);
    }
}

/// How far round a spot (past `SLOT_LENGTH`) setting its car down may look at the ground
/// (m): more than it does (the ground under its wheels and box).
const LOOKS: f32 = crate::terrain::stream::MARGIN;

/// Works the spots out when the map is new, the cars when the catalogue is or (a streamed
/// map) groups came or went (only those of spots a group came or went near), and puts
/// their boxes into the obstacles wherever they aren't (built anew from the map).
pub fn park(
    mut terrain: ResMut<Terrain>,
    catalogue: Option<Res<Current>>,
    mut parked: ResMut<ParkedCars>,
) {
    let fingerprint = catalogue.as_ref().map(|c| c.fingerprint());
    let new_map = parked.map != Some(terrain.fingerprint);
    // (Only marked changed when the cars are.)
    let p = parked.bypass_change_detection();
    if new_map {
        p.spots = spots_of(&terrain);
        p.map = Some(terrain.fingerprint);
        let reach = SLOT_LENGTH + LOOKS;
        p.by_group = ByGroup::new(
            &terrain,
            p.spots.iter().map(|s| (s.at - reach, s.at + reach)),
        );
    }
    if new_map || p.catalogue != fingerprint {
        p.catalogue = fingerprint;
        p.following.forget();
        p.at = vec![None; p.spots.len()];
        p.generation += 1;
    }
    let mut changed = false;
    if let Some(followed) = p.following.follow(&terrain) {
        let at = &p.at;
        let redo = to_redo(&followed, &p.by_group, at.len(), |k| at[k].is_some());
        changed = followed.new;
        if let Some(catalogue) = &catalogue
            && let Some(choice) = Choice::of(catalogue)
        {
            for k in redo {
                let car = car_at(&terrain, catalogue, &choice, &p.spots[k]);
                changed |= car.is_some() || p.at[k].is_some();
                p.at[k] = car;
            }
        }
        if changed {
            (p.cars, p.spot_of) = (p.at.iter().enumerate())
                .filter_map(|(k, car)| Some((car.clone()?, k)))
                .unzip();
        }
    }
    if changed {
        parked.set_changed();
    }
    let boxes = terrain.obstacles.parked();
    if new_map || boxes.len() != parked.cars.len() || changed {
        let solids = parked.cars.iter().map(|car| car.solid).collect();
        terrain.obstacles = terrain.obstacles.with_parked(solids);
    }
}

/// The spots on `terrain` (worked out once per map in a process: the tests' players
/// and server share them; a streamed map's are its layer's).
fn spots_of(terrain: &Terrain) -> Arc<Vec<Spot>> {
    if let Some(overview) = terrain.overview() {
        return Arc::new(overview.spots.clone());
    }
    static KNOWN: Mutex<Option<(u64, Arc<Vec<Spot>>)>> = Mutex::new(None);
    // (Made-up terrains, the tests', have no fingerprint: always worked out.)
    let known = terrain.fingerprint != 0;
    if known
        && let Some((map, spots)) = KNOWN.lock().unwrap().as_ref()
        && *map == terrain.fingerprint
    {
        return spots.clone();
    }
    let spots = Arc::new(spots(terrain, &map_obstacles(terrain)));
    if known {
        *KNOWN.lock().unwrap() = Some((terrain.fingerprint, spots.clone()));
    }
    spots
}

/// The terrain's obstacles without parked cars.
fn map_obstacles(terrain: &Terrain) -> std::borrow::Cow<'_, Obstacles> {
    if terrain.obstacles.parked().is_empty() {
        std::borrow::Cow::Borrowed(&terrain.obstacles)
    } else {
        std::borrow::Cow::Owned(terrain.obstacles.with_parked(Vec::new()))
    }
}

/// Where cars are parked on `terrain`, whose map obstacles are `obstacles`: at most one
/// per house, on its drive (`HOUSE_SHARE` of the houses with a drive), or per farm
/// building, in its yard (`FARM_SHARE` of those with room), in the order of the map's
/// buildings.
pub fn spots(terrain: &Terrain, obstacles: &Obstacles) -> Vec<Spot> {
    let plants = Grid::new(terrain.plants.iter().map(|plant| plant.at));
    let mut drives: std::collections::HashMap<usize, Vec<&Drive>> = Default::default();
    for drive in terrain.drives.iter().filter(|d| d.for_cars()) {
        drives.entry(drive.house).or_default().push(drive);
    }
    let gates = crate::fences::gates(&terrain.fences);
    let mut taken: Vec<Spot> = Vec::new();
    let mut near_taken = Grid::new(std::iter::empty());
    for (index, building) in terrain.buildings.iter().enumerate() {
        let farm = match building.kind {
            BuildingKind::Barn => true,
            _ if drives.contains_key(&index) => false,
            _ => continue,
        };
        let hash = hash(building.id);
        if share(hash) >= if farm { FARM_SHARE } else { HOUSE_SHARE } {
            continue;
        }
        let nose_in = share(mix(hash)) < NOSE_IN;
        let places: Vec<(Vec2, Vec2)> = if farm {
            let Some(front) = building.front else {
                continue;
            };
            let forward = if nose_in { -front } else { front };
            yard_places(building, front, hash)
                .into_iter()
                .map(|at| (at, forward))
                .collect()
        } else {
            drive_places(&drives[&index], nose_in)
        };
        for (at, forward) in places {
            let spot = Spot { at, forward, hash };
            if fits(terrain, obstacles, &plants, spot, farm)
                && !gates.iter().any(|gate| in_gate(gate, spot))
                && !(near_taken.near(at, SLOT_LENGTH + 1.0))
                    .any(|p| p.distance(at) < SLOT_LENGTH + 1.0)
            {
                near_taken.add(at);
                taken.push(spot);
                break;
            }
        }
    }
    taken
}

/// Whether a car there would stand in the way in through a farmyard's open gate.
fn in_gate(gate: &crate::fences::Gate, spot: Spot) -> bool {
    let side = Vec2::new(-spot.forward.y, spot.forward.x);
    (-2..=2).any(|i| {
        (-1..=1).any(|j| {
            gate.way_in(
                spot.at
                    + spot.forward * (i as f32 * SLOT_LENGTH / 4.0)
                    + side * (j as f32 * SLOT_WIDTH / 2.0),
            )
        })
    })
}

/// Places on a house's drives: at a drive's end (before the garage, beside or in front
/// of the house), or a little nearer the road, the car along it, its nose to the end if
/// `nose_in`.
fn drive_places(drives: &[&Drive], nose_in: bool) -> Vec<(Vec2, Vec2)> {
    let mut places = Vec::new();
    for drive in drives {
        let along = (drive.end - drive.mouth).normalize_or_zero();
        let forward = if nose_in { along } else { -along };
        for back in [0.3, 1.3, 2.3] {
            let at = drive.end - along * (SLOT_LENGTH / 2.0 + back);
            if (at - drive.mouth).dot(along) > SLOT_LENGTH / 2.0 {
                places.push((at, forward));
            }
        }
    }
    places
}

/// Places in a farm's yard: beside the building, its nose to the street, or in front of
/// it.
fn yard_places(building: &crate::terrain::Building, front: Vec2, hash: u64) -> Vec<Vec2> {
    // The building in the frame of its front: its middle, how far its wall is in front,
    // and how far it reaches to either side.
    let outline = &building.outline;
    let middle = outline.iter().copied().sum::<Vec2>() / outline.len() as f32;
    let side = Vec2::new(-front.y, front.x);
    let (mut wall, mut left, mut right) = (f32::MIN, f32::MAX, f32::MIN);
    for &p in outline {
        wall = wall.max((p - middle).dot(front));
        left = left.min((p - middle).dot(side));
        right = right.max((p - middle).dot(side));
    }
    let (length, width) = (SLOT_LENGTH / 2.0, SLOT_WIDTH / 2.0);
    let beside = |reach: f32, out: f32| {
        middle + side * (reach + out * (BESIDE + width)) + front * (wall + OUT_FRONT - length)
    };
    let ahead =
        |t: f32| middle + side * (left + (right - left) * t) + front * (wall + IN_FRONT + length);
    let mut places = if hash & 1 == 0 {
        [beside(right, 1.0), beside(left, -1.0)]
    } else {
        [beside(left, -1.0), beside(right, 1.0)]
    }
    .to_vec();
    places.extend([ahead(0.5), ahead(0.25), ahead(0.75)]);
    places
}

/// Whether a car fits at `spot`: on the map, inside the barricades, on a garden, a yard
/// (a farm's must be) or paved ground that's no lot, near none of the roads, lots,
/// obstacles, bushes or water, on ground that's nearly level.
fn fits(terrain: &Terrain, obstacles: &Obstacles, plants: &Grid, spot: Spot, farm: bool) -> bool {
    let (forward, side) = (spot.forward, Vec2::new(-spot.forward.y, spot.forward.x));
    let (length, width) = (SLOT_LENGTH / 2.0, SLOT_WIDTH / 2.0);
    // Points over the slot, on its outline and through its middle, and (for the lots)
    // round it further out.
    let over = |reach: f32, wide: f32| {
        (0..5).flat_map(move |i| {
            (0..3).map(move |j| {
                let (a, b) = (i as f32 / 2.0 - 1.0, j as f32 - 1.0);
                spot.at + forward * a * reach + side * b * wide
            })
        })
    };
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for p in over(length, width) {
        if !terrain.has(p.x, p.y)
            || !terrain.within(p, crate::terrain::EDGE_BARRICADES + EDGE_GAP)
            || terrain.road_clearance(p, ROAD_GAP) < ROAD_GAP
            || terrain.water(p.x, p.y).is_some()
            || !matches!(
                terrain.land_class(p.x, p.y),
                class::RESIDENTIAL | class::LAWN | class::YARD | class::PAVED
            )
        {
            return false;
        }
        let height = terrain.land(p.x, p.y).0;
        (low, high) = (low.min(height), high.max(height));
    }
    if high - low > MOST_RISE
        || (farm && terrain.land_class(spot.at.x, spot.at.y) != class::YARD)
        || over(length + LOT_GAP, width + LOT_GAP).any(|p| terrain.lot_at(p).is_some())
    {
        return false;
    }
    let reach = length + OBSTACLE_GAP;
    let mine = Rect {
        at: spot.at,
        axis: forward,
        half: Vec2::new(length, width) + OBSTACLE_GAP,
    };
    if (obstacles.near(spot.at, reach + 1.0)).any(|o| {
        let axis = Vec2::from_angle(o.angle);
        mine.overlaps(&Rect {
            at: o.center,
            axis,
            half: o.half,
        })
    }) {
        return false;
    }
    let plant_reach = width + PLANT_GAP;
    !(plants.near(spot.at, length + PLANT_GAP)).any(|p| {
        let local = p - spot.at;
        local.dot(forward).abs() < length + PLANT_GAP && local.dot(side).abs() < plant_reach
    })
}

/// A rectangle in the xz plane: its middle, the unit axis its first half runs along,
/// and its half sides.
struct Rect {
    at: Vec2,
    axis: Vec2,
    half: Vec2,
}

impl Rect {
    /// Whether it overlaps `other` (separating axes).
    fn overlaps(&self, other: &Rect) -> bool {
        let axes = [
            self.axis,
            Vec2::new(-self.axis.y, self.axis.x),
            other.axis,
            Vec2::new(-other.axis.y, other.axis.x),
        ];
        let d = other.at - self.at;
        axes.iter().all(|&n| {
            let reach = |r: &Rect| {
                let side = Vec2::new(-r.axis.y, r.axis.x);
                r.half.x * r.axis.dot(n).abs() + r.half.y * side.dot(n).abs()
            };
            d.dot(n).abs() <= reach(self) + reach(other)
        })
    }
}

/// Points in cells, to find those near a place.
struct Grid(std::collections::HashMap<(i32, i32), Vec<Vec2>>);

impl Grid {
    const CELL: f32 = 8.0;

    fn new(points: impl Iterator<Item = Vec2>) -> Self {
        let mut grid = Self(Default::default());
        for p in points {
            grid.add(p);
        }
        grid
    }

    fn cell(p: Vec2) -> (i32, i32) {
        let c = (p / Self::CELL).floor();
        (c.x as i32, c.y as i32)
    }

    fn add(&mut self, p: Vec2) {
        self.0.entry(Self::cell(p)).or_default().push(p);
    }

    /// The points in the cells within `reach` of `p`.
    fn near(&self, p: Vec2, reach: f32) -> impl Iterator<Item = Vec2> + '_ {
        let ((x0, z0), (x1, z1)) = (Self::cell(p - reach), Self::cell(p + reach));
        (z0..=z1)
            .flat_map(move |z| (x0..=x1).map(move |x| (x, z)))
            .flat_map(|cell| self.0.get(&cell).into_iter().flatten().copied())
    }
}

/// The cars at `spots` from `catalogue`: a chassis that fits the slot by how often it's
/// in traffic, in a factory paint, both by the spot's hash; set on the ground. On a
/// streamed map only those whose ground is here (each as on the whole map).
pub fn cars(terrain: &Terrain, spots: &[Spot], catalogue: &Shared) -> Vec<ParkedCar> {
    let Some(choice) = Choice::of(catalogue) else {
        return Vec::new();
    };
    (spots.iter())
        .filter_map(|spot| car_at(terrain, catalogue, &choice, spot))
        .collect()
}

/// What a parked car is chosen among: the chassis that fit, with their boxes, how often
/// each comes in all, and the factory paints.
struct Choice {
    hulls: Vec<(usize, crate::physics::collision::Obb)>,
    total: f32,
    paints: Vec<usize>,
}

impl Choice {
    /// `None` if no chassis fits or there's no paint.
    fn of(catalogue: &Shared) -> Option<Self> {
        let hulls: Vec<_> = (0..catalogue.chassis.len())
            .map(|chassis| (chassis, TrafficCar::parked(catalogue, chassis, 0).hull))
            .filter(|(chassis, hull)| {
                catalogue.chassis[*chassis].traffic > 0.0
                    && hull.half.z * 2.0 <= SLOT_LENGTH
                    && hull.half.x * 2.0 <= SLOT_WIDTH
            })
            .collect();
        let total: f32 = hulls
            .iter()
            .map(|(chassis, _)| catalogue.chassis[*chassis].traffic)
            .sum();
        let paints: Vec<usize> = (0..catalogue.paints.len())
            .filter(|&paint| !catalogue.paints[paint].shop)
            .collect();
        (!hulls.is_empty() && !paints.is_empty()).then_some(Self {
            hulls,
            total,
            paints,
        })
    }
}

/// The car at `spot` (`cars`), if its ground is here.
fn car_at(
    terrain: &Terrain,
    catalogue: &Shared,
    choice: &Choice,
    spot: &Spot,
) -> Option<ParkedCar> {
    // (Only those near the chunks here are tried.)
    if !terrain.resident(spot.at.x, spot.at.y) {
        return None;
    }
    let roll = share(mix(spot.hash ^ 1)) * choice.total;
    let mut sum = 0.0;
    let &(chassis, _) = (choice.hulls.iter())
        .find(|(chassis, _)| {
            sum += catalogue.chassis[*chassis].traffic;
            roll < sum
        })
        .unwrap_or(choice.hulls.last().unwrap());
    let paint = choice.paints[(mix(spot.hash ^ 2) % choice.paints.len() as u64) as usize];
    let (car, missed) =
        crate::terrain::watch_missing(|| place(terrain, catalogue, spot, chassis, paint));
    (!missed).then_some(car)
}

/// The car `chassis` in `paint` set down at `spot`: its box's middle over the spot's.
fn place(
    terrain: &Terrain,
    catalogue: &Shared,
    spot: &Spot,
    chassis: usize,
    paint: usize,
) -> ParkedCar {
    let mut car = TrafficCar::parked(catalogue, chassis, paint);
    let hull = car.hull;
    // The design origin, so that the box's middle (behind it by `hull.center.z`, the
    // design frame's z pointing back) is over the spot.
    let origin = spot.at + spot.forward * hull.center.z;
    let reach = spot.forward * car.wheels.wheelbase / 2.0;
    car.body.position = Vec3::new(origin.x, terrain.land(origin.x, origin.y).0 + 1.0, origin.y);
    car.place(terrain, origin + reach, origin - reach, 0.0, 0.0);
    let (position, rotation) = (car.body.position, car.body.rotation);
    let middle = position + rotation * hull.center;
    // Upright, from the lowest ground under it to its roof on the highest.
    let corners = [-1.0, 1.0].map(|a| {
        [-1.0, 1.0].map(|b| {
            let p = middle.xz()
                + spot.forward * a * hull.half.z
                + Vec2::new(-spot.forward.y, spot.forward.x) * b * hull.half.x;
            terrain.land(p.x, p.y).0
        })
    });
    let ground = corners.as_flattened();
    let low = ground.iter().copied().fold(f32::MAX, f32::min);
    let high = ground.iter().copied().fold(f32::MIN, f32::max);
    ParkedCar {
        chassis,
        paint,
        position,
        rotation,
        solid: Upright {
            center: middle.xz(),
            half: Vec2::new(hull.half.z, hull.half.x),
            bottom: low - 0.3,
            top: high + hull.center.y + hull.half.y,
            angle: spot.forward.to_angle(),
        },
    }
}

/// The game draws the parked cars near the camera.
pub struct ShowParkedPlugin;

impl Plugin for ShowParkedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .add_systems(Update, show_parked.before(crate::car::Placed));
    }
}

/// A parked car drawn (by its spot's place in the map's spots): drawn as any car with
/// `Looks` and `Motion`, but never heard, and its lamps stay dark.
#[derive(Component, Clone, Copy, Debug)]
pub struct Parked(pub usize);

/// The parked cars drawn, by their spots, and the cars' generation they're of
/// (`ParkedCars::generation`).
#[derive(Resource, Default)]
struct Shown {
    entities: std::collections::HashMap<usize, Entity>,
    generation: u64,
}

/// Draws the parked cars within `SHOW` of the camera and takes those past `HIDE` away,
/// or gone (their ground went); all of them anew when the map or catalogue change.
fn show_parked(
    mut commands: Commands,
    parked: Res<ParkedCars>,
    catalogue: Option<Res<Current>>,
    mut factory: ResMut<super::FactoryLooks>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    mut shown: ResMut<Shown>,
) {
    if shown.generation != parked.generation {
        shown.generation = parked.generation;
        for (_, entity) in shown.entities.drain() {
            commands.entity(entity).try_despawn();
        }
    }
    let (Some(catalogue), Ok(camera)) = (catalogue, cameras.single()) else {
        return;
    };
    let eye = camera.translation().xz();
    shown.entities.retain(|&k, entity| {
        let keep = (parked.at.get(k))
            .and_then(Option::as_ref)
            .is_some_and(|car| car.position.xz().distance(eye) < HIDE);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    for (car, &k) in parked.cars.iter().zip(&parked.spot_of) {
        if shown.entities.contains_key(&k) || car.position.xz().distance(eye) > SHOW {
            continue;
        }
        let looks: Looks = factory.get(&catalogue, car.chassis, car.paint);
        let motion: Motion = crate::scene::at_rest(&looks);
        let transform =
            Transform::from_translation(car.position - car.rotation * looks.body_offset)
                .with_rotation(car.rotation);
        let entity =
            (commands.spawn((Parked(k), looks, motion, transform, Visibility::default()))).id();
        shown.entities.insert(k, entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Spawn;
    use crate::traffic::network::Network;

    /// Gerach with its obstacles and parked cars from the built-in catalogue.
    fn gerach() -> (Terrain, Vec<Spot>, Vec<ParkedCar>) {
        let terrain = Terrain::baked();
        let start = std::time::Instant::now();
        let spots = spots(&terrain, &terrain.obstacles);
        let found = start.elapsed();
        let cars = cars(&terrain, &spots, &crate::catalogue::builtin());
        println!(
            "{} parked cars ({} houses, {} buildings) found in {found:?}, set down in {:?}",
            cars.len(),
            (terrain.buildings.iter())
                .filter(|b| b.kind == BuildingKind::House)
                .count(),
            terrain.buildings.len(),
            start.elapsed() - found
        );
        (terrain, spots, cars)
    }

    /// The corners and middle of a box.
    fn outline(solid: &Upright) -> [Vec2; 5] {
        let axis = Vec2::from_angle(solid.angle);
        let side = Vec2::new(-axis.y, axis.x);
        let (a, b) = (axis * solid.half.x, side * solid.half.y);
        let c = solid.center;
        [c, c + a + b, c + a - b, c - a + b, c - a - b]
    }

    /// No parked car stands on a road, path or sidewalk, near a lane traffic drives, in or
    /// by a parking lot, or in another's way.
    #[test]
    fn parked_cars_keep_off_roads_lanes_and_lots() {
        let (terrain, _, cars) = gerach();
        assert!(cars.len() > 100, "{} parked cars", cars.len());
        for car in &cars {
            for p in outline(&car.solid) {
                let clear = terrain.road_clearance(p, 2.0);
                assert!(clear > 1.5, "a car at {p} is {clear} m off a road");
                assert!(terrain.lot_at(p).is_none(), "a car at {p} in a lot");
            }
        }
        let solids = Obstacles::new(cars.iter().map(|c| c.solid).collect(), 8.0);
        let network = Network::new(&terrain);
        let mut points = 0;
        for edge in &network.edges {
            for lane in edge
                .lanes
                .iter()
                .chain(edge.turns.iter().flatten().flatten())
            {
                for &p in &lane.points {
                    points += 1;
                    for solid in solids.near(p, 4.0) {
                        let local = p - solid.center;
                        let axis = Vec2::from_angle(solid.angle);
                        let side = Vec2::new(-axis.y, axis.x);
                        let off = Vec2::new(
                            local.dot(axis).abs() - solid.half.x,
                            local.dot(side).abs() - solid.half.y,
                        );
                        let distance = off.max(Vec2::ZERO).length();
                        assert!(
                            distance > 2.5,
                            "a lane at {p} {distance} m off a parked car"
                        );
                    }
                }
            }
        }
        assert!(points > 10_000, "{points} lane points");
        // None overlap another.
        for (i, car) in cars.iter().enumerate() {
            for other in &cars[i + 1..] {
                assert!(car.solid.center.distance(other.solid.center) > SLOT_LENGTH);
            }
        }
    }

    /// Every parked car stands on a drive (its box's middle and corners), or in a farm's
    /// yard.
    #[test]
    fn parked_cars_stand_on_drives() {
        let (terrain, _, cars) = gerach();
        let mut on_drives = 0;
        for car in &cars {
            let points = outline(&car.solid);
            if terrain.land_class(points[0].x, points[0].y) == class::YARD {
                continue;
            }
            for p in points {
                let drive = terrain.drive_at(p);
                assert!(
                    drive.is_some_and(|d| d.for_cars()),
                    "a car at {} off a drive at {p}",
                    car.solid.center
                );
            }
            on_drives += 1;
        }
        assert!(on_drives > 500, "{on_drives} cars on drives");
    }

    /// Some houses in Gerach have a car in front, not all of them.
    #[test]
    fn some_houses_in_gerach_have_a_car_parked() {
        let (terrain, _, cars) = gerach();
        let village = Spawn::DEFAULT.at;
        let near = |p: Vec2| p.distance(village) < 400.0;
        let houses = (terrain.buildings.iter())
            .filter(|b| b.kind == BuildingKind::House && near(b.outline[0]))
            .count();
        let parked = cars.iter().filter(|c| near(c.position.xz())).count();
        println!("{parked} cars parked at {houses} houses round Gerach's middle");
        assert!(parked >= 10, "{parked} parked");
        assert!(parked * 3 < houses, "{parked} parked at {houses} houses");
    }

    /// A streamed map (the web game's) parks the cars the whole map has, where their
    /// ground is here, each the same to the bit: its spots are the layer's, a car stands
    /// only where all its ground is here, and the cars stay in the obstacles as groups
    /// come and go.
    #[test]
    fn a_streamed_map_parks_the_whole_maps_cars_where_their_ground_is_here() {
        use crate::terrain::stream::tests::{gerach as split_gerach, streamed};
        let (whole, spots, cars) = gerach();
        let bits = |c: &ParkedCar| {
            let s = c.solid;
            [
                s.center.x, s.center.y, s.half.x, s.half.y, s.bottom, s.top, s.angle,
            ]
            .map(f32::to_bits)
        };
        let all: std::collections::HashSet<_> = cars.iter().map(bits).collect();
        // The group with the most cars, and those round it.
        let g = (whole.groups().into_iter())
            .max_by_key(|&g| {
                let chunks = whole.group_chunks(g);
                (cars.iter())
                    .filter(|c| chunks.contains(&whole.chunk_at(c.position.xz())))
                    .count()
            })
            .unwrap();
        let mut part = streamed(|h| h.x.abs_diff(g.x) <= 1 && h.y.abs_diff(g.y) <= 1);
        assert_eq!(part.overview().unwrap().spots, spots);
        let here = super::cars(&part, &spots, &crate::catalogue::builtin());
        assert!(
            here.iter().all(|c| all.contains(&bits(c))),
            "a car not the whole map's"
        );
        let inner = whole.group_chunks(g);
        let theirs = (cars.iter())
            .filter(|c| inner.contains(&whole.chunk_at(c.position.xz())))
            .count();
        let mine: std::collections::HashSet<_> = here.iter().map(bits).collect();
        for car in cars
            .iter()
            .filter(|c| inner.contains(&whole.chunk_at(c.position.xz())))
        {
            assert!(mine.contains(&bits(car)), "{:?} isn't parked", car.position);
        }
        println!("{} cars here, {theirs} in the middle group", here.len());
        assert!(theirs > 5);
        // Kept through groups coming and going.
        part.obstacles = part
            .obstacles
            .with_parked(here.iter().map(|c| c.solid).collect());
        let (_, split) = split_gerach();
        let other = (split.groups.iter()).find(|(h, _)| !part.groups_here().contains(h));
        part.change_groups(&[other.unwrap().1.as_slice()], &[g])
            .unwrap();
        assert_eq!(part.obstacles.parked().len(), here.len());
    }

    /// An app parking cars on `terrain` and drawing those near `eye`.
    fn parking(terrain: Terrain, eye: Vec2) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, ParkedPlugin, ShowParkedPlugin))
            .init_resource::<super::super::FactoryLooks>()
            .insert_resource(Current(crate::catalogue::builtin()))
            .insert_resource(terrain);
        app.world_mut().spawn((
            Camera3d::default(),
            GlobalTransform::from_translation(Vec3::new(eye.x, 0.0, eye.y)),
        ));
        app.update();
        app
    }

    /// What `parked` sees.
    type Seen = (
        Vec<(usize, [u32; 7])>,
        Vec<[u32; 7]>,
        Vec<(usize, [u32; 3])>,
    );

    /// The cars parked (each one's spot and box), their boxes in the obstacles and the
    /// cars drawn (spot and place), as bits.
    fn parked(app: &mut App) -> Seen {
        let bits = |s: &Upright| {
            [
                s.center.x, s.center.y, s.half.x, s.half.y, s.bottom, s.top, s.angle,
            ]
            .map(f32::to_bits)
        };
        let world = app.world();
        let cars = world.resource::<ParkedCars>();
        let list = (cars.spot_of.iter().copied())
            .zip(cars.cars.iter().map(|c| bits(&c.solid)))
            .collect();
        let boxes = (world.resource::<Terrain>().obstacles.parked().iter())
            .map(bits)
            .collect();
        let mut drawn: Vec<_> = (app.world_mut())
            .query::<(&Parked, &Transform)>()
            .iter(app.world())
            .map(|(p, t)| (p.0, t.translation.to_array().map(f32::to_bits)))
            .collect();
        drawn.sort_unstable();
        (list, boxes, drawn)
    }

    /// A streamed map's groups coming and going in any order park and draw the cars that
    /// parking them all at once with the groups here at the end does, to the bit, their
    /// boxes in the obstacles in the same order.
    #[test]
    fn parked_cars_follow_the_groups_as_parked_all_at_once() {
        use crate::terrain::stream::change_groups;
        use crate::terrain::stream::tests::{comings_and_goings, gerach, group_files, streamed};
        let (whole, split) = gerach();
        let eye = Spawn::DEFAULT.at;
        let pool = whole.groups_near(eye, 900.0);
        for seed in 1..=3 {
            let (batches, here) = comings_and_goings(&pool, 6, seed);
            let mut app = parking(Terrain::from_layer(&split.layer).unwrap(), eye);
            for (came, went) in &batches {
                change_groups(app.world_mut(), &group_files(came), went).unwrap();
                app.update();
            }
            let mut fresh = parking(streamed(|g| here.contains(&g)), eye);
            let (mine, theirs) = (parked(&mut app), parked(&mut fresh));
            println!(
                "seed {seed}: {} cars parked, {} drawn",
                mine.0.len(),
                mine.2.len()
            );
            assert!(!mine.0.is_empty() && !mine.2.is_empty());
            assert!(
                mine.0 == theirs.0,
                "seed {seed}: not the cars parked at once"
            );
            assert!(mine.1 == theirs.1, "seed {seed}: not their boxes");
            assert!(mine.2 == theirs.2, "seed {seed}: not those drawn at once");
        }
    }

    /// The server and the game find the same cars: the map read anew (as a server's map
    /// is), the same spots; with the parked cars in, the spots stay the same.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn parked_cars_are_the_same_on_every_side() {
        let (terrain, spots, cars) = gerach();
        let again = Terrain::parse(Terrain::baked_file()).unwrap();
        assert_eq!(super::spots(&again, &again.obstacles), spots);
        let solids: Vec<Upright> = cars.iter().map(|c| c.solid).collect();
        let with = terrain.obstacles.with_parked(solids.clone());
        assert_eq!(with.parked().len(), cars.len());
        assert_eq!(with.len(), terrain.obstacles.len());
        let mut parked = again.clone();
        parked.obstacles = with;
        let bare = map_obstacles(&parked);
        assert!(bare.parked().is_empty());
        assert_eq!(bare.len(), again.obstacles.len());
        assert_eq!(super::spots(&parked, &bare), spots);
    }
}
