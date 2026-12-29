//! Traffic round cars that aren't an app's, for tests: as the server's steps have it, repeatable.

use std::time::Duration;

use super::*;

/// The traffic and the players' cars it minds.
pub(crate) struct Bench {
    world: World,
    visitors: Vec<Entity>,
    steps: u64,
}

/// A traffic car as it is.
pub(crate) struct There {
    pub id: u32,
    pub body: RigidBody,
    pub hull: Obb,
    /// Its driver's still at the wheel.
    pub drives: bool,
    pub signals: [bool; 2],
}

impl Bench {
    /// At most `cars` round each player (`Traffic::cars`), coming as `seed` has it.
    pub fn new(terrain: &Terrain, cars: usize, seed: u64) -> Self {
        let mut world = World::new();
        let network = Network::new(terrain);
        let mut spawner = Spawner::new(&network).with_fences(terrain);
        spawner.seeded(seed);
        world.insert_resource(terrain.clone());
        world.insert_resource(network);
        world.insert_resource(spawner);
        world.insert_resource(Current(crate::catalogue::builtin()));
        world.insert_resource(Traffic { cars, ..default() });
        world.init_resource::<CarNumbers>();
        world.init_resource::<Time>();
        world.init_resource::<Time<Real>>();
        world.init_resource::<Time<Fixed>>();
        Self {
            world,
            visitors: Vec::new(),
            steps: 0,
        }
    }

    /// Only these: each driven along the road nearest to a place, the way it points, as fast as
    /// that (m/s; a slow one is a tractor, one that stands is broken down).
    pub fn only(&mut self, cars: &[(Vec2, Vec2)]) {
        self.world.resource_mut::<Traffic>().cars = 0;
        let world = &mut self.world;
        let made: Vec<TrafficCar> = {
            let (network, terrain) = (world.resource::<Network>(), world.resource::<Terrain>());
            let catalogue = &world.resource::<Current>().0;
            (cars.iter().enumerate())
                .map(|(i, &(at, velocity))| {
                    let spots = &world.resource::<Spawner>().spots;
                    let way = |leg: Leg, s: f32| network.lane(leg).direction(s);
                    let &(leg, s, _) = (spots.iter())
                        .filter(|(leg, s, _)| way(*leg, *s).dot(velocity.normalize()) > 0.7)
                        .min_by(|a, b| a.2.distance(at).total_cmp(&b.2.distance(at)))
                        .expect("no road that way");
                    let along = (at - network.lane(leg).point(s)).dot(way(leg, s));
                    let s = (s + along).clamp(1.0, network.lane(leg).length() - 1.0);
                    let temper = Temperament::keen(1.0);
                    let cars = (catalogue, network, terrain);
                    if (1.0..10.0).contains(&velocity.length()) {
                        let rng = &mut Rng(i as u64 + 1);
                        return TrafficCar::tractor((network, terrain), (leg, s), false, rng);
                    }
                    let mut car = TrafficCar::new(cars, 0, 0, leg, s, temper, i as u64 + 1);
                    let driver = car.driver.as_mut().unwrap();
                    driver.speed = velocity.length();
                    driver.shifter.cruise(velocity.length());
                    car
                })
                .collect()
        };
        for (car, (_, velocity)) in made.into_iter().zip(cars) {
            let mut car = car;
            car.id = self.world.resource_mut::<CarNumbers>().take();
            if velocity.length() < 1.0 {
                // (Whoever drives it doesn't go on.)
                car.driver = None;
                car.broken = true;
                car.body.velocity = Vec3::ZERO;
            }
            self.world.spawn((
                Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
                car,
                Realm::NORMAL,
            ));
        }
    }

    /// The cars there are.
    pub fn cars(&mut self) -> Vec<There> {
        let mut cars = self.world.query::<&TrafficCar>();
        (cars.iter(&self.world))
            .filter(|car| !car.gone)
            .map(|car| There {
                id: car.id,
                body: car.body.clone(),
                hull: car.hull,
                drives: car.driver.is_some(),
                signals: car.signals(),
            })
            .collect()
    }

    /// A step, the players' cars being there.
    pub fn step(&mut self, players: &[(RigidBody, Obb)]) {
        let dt = Duration::from_secs_f32(crate::sim::STEP);
        self.world.resource_mut::<Time>().advance_by(dt);
        self.world
            .resource_mut::<Time<Real>>()
            .update_with_duration(dt);
        for (i, (body, hull)) in players.iter().enumerate() {
            let here = (
                Visitor {
                    body: body.clone(),
                    hull: *hull,
                    horn: false,
                },
                Transform::from_translation(body.position),
            );
            match self.visitors.get(i) {
                Some(&entity) => {
                    self.world.entity_mut(entity).insert(here);
                }
                None => {
                    let entity = self.world.spawn((here, Anchor, Realm::NORMAL)).id();
                    self.visitors.push(entity);
                }
            }
        }
        if self.steps.is_multiple_of(2) && self.world.resource::<Traffic>().cars > 0 {
            self.world.run_system_cached(populate).unwrap();
        }
        self.world.run_system_cached(step).unwrap();
        self.steps += 1;
    }
}
