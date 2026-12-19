//! Traffic's tests, by topic in the files beside this one; the helpers several of them
//! share are here.

use super::*;
use crate::terrain::Spawn;

mod breakdowns;
mod bridge;
mod carriageways;
mod density;
mod drivers;
mod giving_way;
mod lanes;
mod lorries;
mod passing;
mod rig_sound;
mod tractors;

/// A driver whose front axle is `s` along the first leg of `route` (planned on from
/// there), in the first chassis.
fn on_route(world: (&Shared, &Network, &Terrain), route: &[Leg], s: f32, seed: u64) -> TrafficCar {
    on_route_in(world, 0, route, s, seed)
}

/// A driver as `on_route`, in the catalogue's `chassis` (its body and its powertrain, an
/// automatic if its seed says so, as traffic's).
fn on_route_in(
    world: (&Shared, &Network, &Terrain),
    chassis: usize,
    route: &[Leg],
    s: f32,
    seed: u64,
) -> TrafficCar {
    let (_, network, terrain) = world;
    let temper = Temperament::keen(1.0);
    let mut car = TrafficCar::new(world, chassis, 0, route[0], s, temper, seed);
    let wheelbase = car.wheels.wheelbase;
    let driver = car.driver.as_mut().unwrap();
    driver.route = route.iter().copied().collect();
    driver.plan(network);
    driver
        .path
        .build(network, &driver.route, driver.start, None);
    let (front, direction) = driver.path.point(0.0);
    driver.rear = front - direction * wheelbase;
    let (rear, speed) = (driver.rear, driver.speed);
    car.place(terrain, front, rear, speed, 0.0);
    car
}

/// Where a point is across a leg's road: how far along the road and right of its
/// centreline (as seen driving the leg).
fn across(terrain: &Terrain, network: &Network, leg: Leg, p: Vec2) -> (f32, f32) {
    let edge = &network.edges[leg.edge as usize];
    let road = &terrain.roads[edge.road as usize];
    let mut best = (f32::INFINITY, 0.0, 0.0);
    for i in 0..road.points.len() - 1 {
        let (a, b) = (road.points[i], road.points[i + 1]);
        let d = b - a;
        if d.length_squared() < 1e-9 {
            continue;
        }
        let t = ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
        let q = a + d * t;
        if q.distance(p) < best.0 {
            let right = d.normalize().perp_dot(p - a);
            best = (q.distance(p), road.along[i] + t * d.length(), right);
        }
    }
    let sign = if leg.forward { 1.0 } else { -1.0 };
    (best.1, sign * best.2)
}

/// What a driver did in a step: the leg it's on, how far along that leg's lane, its
/// front axle, its speed and its indicators.
type Seen = (Leg, f32, Vec2, f32, [bool; 2]);

/// Drives `car` alone (or with `others` standing about) until `done`, what it did
/// each step.
fn drive_along(
    world: (&Shared, &Network, &Terrain),
    car: &mut TrafficCar,
    others: &[&TrafficCar],
    mut done: impl FnMut(&TrafficCar) -> bool,
) -> Vec<Seen> {
    let (catalogue, network, terrain) = world;
    let looks = FactoryLooks::default().get(catalogue, 0, 0);
    let dt = 1.0 / 60.0;
    let mut seen = Vec::new();
    for _ in 0..90 * 60 {
        let vehicles: Vec<Vehicle> = (std::iter::once(&*car).chain(others.iter().copied()))
            .map(|car| car.vehicle(None))
            .collect();
        drive(car, 0, &vehicles, network, terrain, dt);
        let Some(driver) = car.driver.as_ref() else {
            break;
        };
        for other in others {
            assert!(
                car.placed_hull().contact(&other.placed_hull()).is_none(),
                "ran into a car"
            );
        }
        // (Where it drives: beside its path in a lane it's in or moving to.)
        let (front, _) = driver.front(&driver.path);
        let s = driver.start + driver.along;
        let indicators = car.motion(&looks).lamps.indicators;
        seen.push((driver.route[0], s, front, driver.speed, indicators));
        if done(car) {
            break;
        }
    }
    seen
}

/// The longest leg of a motorway carriageway, the way it's driven.
fn a_carriageway(network: &Network) -> Leg {
    let edge = (0..network.edges.len())
        .filter(|&e| network.edges[e].carriageway)
        .max_by(|&a, &b| network.edges[a].length.total_cmp(&network.edges[b].length))
        .expect("a carriageway");
    Leg {
        edge: edge as u32,
        forward: network.edges[edge].oneway > 0,
    }
}

std::thread_local! {
    /// The server's clock as `step_all` keeps it, for the traffic lights: from 0 in each
    /// test (each runs on a thread of its own), on by each step.
    static CLOCK: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// Steps `cars` (and players' `visitors`) as `step` does: who goes into narrow parts
/// and (with `give`) at junctions (the lights by `CLOCK`), then each driver or wreck;
/// cars that touch crash. How many crashed in the step.
fn step_all(
    (network, terrain): (&Network, &Terrain),
    cars: &mut [TrafficCar],
    visitors: &[Visitor],
    give: bool,
    dt: f32,
) -> usize {
    // (Those gone, as `step` despawns them, far away.)
    let vehicles: Vec<Vehicle> = (cars.iter())
        .map(|car| {
            let mut vehicle = car.vehicle(None);
            if car.gone {
                vehicle.at = Vec2::splat(1e9);
            }
            vehicle
        })
        .chain(visitors.iter().map(|v| Vehicle::of(&v.body, &v.hull, None)))
        .collect();
    let at: Vec<(Vec2, Realm)> = (visitors.iter())
        .map(|v| (v.body.position.xz(), Realm::NORMAL))
        .collect();
    let mut refs: Vec<(&mut TrafficCar, Realm)> =
        cars.iter_mut().map(|car| (car, Realm::NORMAL)).collect();
    admit(network, &mut refs, &at, dt);
    let clock = CLOCK.get();
    CLOCK.set(clock + f64::from(dt));
    if give {
        give_way(network, &mut refs, &vehicles, clock, dt);
    }
    let mut contacts = Vec::new();
    for (i, car) in cars.iter_mut().enumerate() {
        if car.driver.is_some() {
            drive(car, i, &vehicles, network, terrain, dt);
        } else if car.work.is_some() {
            fields::work(car, i, &vehicles, network, terrain, dt);
        } else if !car.gone && !car.broken {
            tumble(car, terrain, &mut contacts, dt);
        }
    }
    let mut crashed = 0;
    for i in 0..cars.len() {
        for j in i + 1..cars.len() {
            let (a, b) = cars.split_at_mut(j);
            let (a, b) = (&mut a[i], &mut b[0]);
            if a.gone || b.gone {
                continue;
            }
            if let Some(contact) = a.placed_hull().contact(&b.placed_hull()) {
                let driven = |car: &TrafficCar| car.driver.is_some() || car.work.is_some();
                crashed += usize::from(driven(a)) + usize::from(driven(b));
                crash(a);
                crash(b);
                collision::resolve(&mut a.body, Some(&mut b.body), &[contact], OBSTACLE, dt);
            }
        }
        for v in visitors {
            let hull = v.hull.placed(v.body.position, v.body.rotation);
            if (cars[i].driver.is_some() || cars[i].work.is_some())
                && cars[i].placed_hull().contact(&hull).is_some()
            {
                crashed += 1;
                crash(&mut cars[i]);
            }
        }
    }
    crashed
}

/// A driver set off `s` along `leg`'s lane with `temper`, going `speed`.
fn set_off(
    world: (&Shared, &Network, &Terrain),
    leg: Leg,
    s: f32,
    temper: Temperament,
    speed: f32,
    seed: u64,
) -> TrafficCar {
    let mut car = on_route(world, &[leg], s, seed);
    let driver = car.driver.as_mut().unwrap();
    (driver.rolled, driver.temper) = (temper, temper);
    driver.speed = speed;
    driver.shifter.cruise(speed);
    car
}
