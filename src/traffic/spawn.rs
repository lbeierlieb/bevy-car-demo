//! Cars coming and going out of sight around the players: where they may appear
//! (`Spawner`) and the system that spawns and despawns them (`populate`).

use super::*;

/// Where cars may appear, and the meshes and materials they're made of.
#[derive(Resource)]
pub(super) struct Spawner {
    /// (leg, distance along its lane, position) every `SPAWN_STEP` along the roads the
    /// way they may be driven (not two-way single-lane ones, nor between them and their
    /// waiting lines: someone may be coming the other way).
    pub(super) spots: Vec<(Leg, f32, Vec2)>,
    rng: Rng,
    /// The first cars may appear nearer, before anything is seen.
    started: bool,
}

impl Spawner {
    pub(super) fn new(network: &Network) -> Self {
        // Not between a narrow part and its waiting lines either (nearer its end than
        // they are, along the road).
        let ends: Vec<(Vec2, f32)> = (network.narrows.parts.iter())
            .flat_map(|part| {
                let first = network.lane(part.legs[0]).points[0];
                let last = *network
                    .lane(*part.legs.last().unwrap())
                    .points
                    .last()
                    .unwrap();
                [first, last].into_iter().zip(&part.ends).map(|(p, end)| {
                    let before = end.lines.iter().map(|l| l.before).fold(0.0, f32::max);
                    (p, before + 5.0)
                })
            })
            .collect();
        let near_narrow = |p: Vec2| ends.iter().any(|&(q, r)| p.distance(q) < r);
        let mut spots = Vec::new();
        let edges = &network.edges;
        for e in (0..edges.len()).filter(|&e| !edges[e].single || edges[e].oneway != 0) {
            for forward in [true, false] {
                let leg = Leg {
                    edge: e as u32,
                    forward,
                };
                if !network.legal(leg) {
                    continue;
                }
                let lane = network.lane(leg);
                let mut s = SPAWN_STEP / 2.0;
                while s < lane.length() {
                    if !near_narrow(lane.point(s)) {
                        spots.push((leg, s, lane.point(s)));
                    }
                    s += SPAWN_STEP;
                }
            }
        }
        Self {
            spots,
            rng: Rng(0x2545_f491_4f6c_dd1d),
            started: false,
        }
    }
}

/// Keeps the number of cars around each player at what's asked for: new ones appear out
/// of everyone's sight on the roads around the player with the fewest, ones left far
/// behind by everyone go (and when there are too many, the one farthest from anyone,
/// among those only near players with too many). Players near each other share the cars
/// around them, so the traffic is as dense where many drive as where one does. Each realm
/// has traffic of its own, around its own players.
#[allow(clippy::too_many_arguments)]
pub(super) fn populate(
    mut commands: Commands,
    traffic: Res<Traffic>,
    network: Res<Network>,
    terrain: Res<Terrain>,
    mut spawner: ResMut<Spawner>,
    mut numbers: ResMut<CarNumbers>,
    catalogue: Res<Current>,
    players: Query<(&Transform, Option<&Realm>), With<Anchor>>,
    others: Query<(Entity, &TrafficCar, Option<&Realm>)>,
) {
    // Each realm's players and cars.
    type Realms<'a> = HashMap<Realm, (Vec<Vec2>, Vec<(Entity, &'a TrafficCar)>)>;
    let mut realms: Realms = HashMap::new();
    for (transform, realm) in &players {
        let entry = realms.entry(Realm::of(realm)).or_default();
        entry.0.push(transform.translation.xz());
    }
    for (entity, car, realm) in &others {
        let entry = realms.entry(Realm::of(realm)).or_default();
        entry.1.push((entity, car));
    }
    let mut started = true;
    for (realm, (centres, cars)) in realms {
        if centres.is_empty() {
            // Nobody's left there.
            for (entity, _) in cars {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let around = Around {
            realm,
            wanted: traffic.cars_in(realm),
            centres: &centres,
            cars: &cars,
        };
        started &= around.populate(
            &mut commands,
            &catalogue,
            &network,
            &terrain,
            &mut spawner,
            &mut numbers,
        );
    }
    spawner.started |= started && !players.is_empty();
}

/// The players of a realm, and its traffic.
struct Around<'a> {
    realm: Realm,
    /// How many cars each player should have around them.
    wanted: usize,
    centres: &'a [Vec2],
    cars: &'a [(Entity, &'a TrafficCar)],
}

impl Around<'_> {
    /// Spawns or despawns a car, if any needs to, and says whether every player had
    /// what they asked for or no room for more (the start is over).
    fn populate(
        &self,
        commands: &mut Commands,
        catalogue: &Shared,
        network: &Network,
        terrain: &Terrain,
        spawner: &mut Spawner,
        numbers: &mut CarNumbers,
    ) -> bool {
        let centres = self.centres;
        let wanted = self.wanted;
        let nearest =
            |p: Vec2| (centres.iter().map(|c| c.distance(p))).fold(f32::INFINITY, f32::min);
        // The cars that stay, and how many are around each player.
        let mut kept = Vec::new();
        let mut around = vec![0; centres.len()];
        for &(entity, car) in self.cars {
            let p = car.body.position.xz();
            let reach = if car.driver.is_some() {
                DESPAWN
            } else {
                DESPAWN_CRASHED
            };
            if nearest(p) > reach {
                commands.entity(entity).despawn();
                continue;
            }
            for (count, c) in around.iter_mut().zip(centres) {
                *count += usize::from(c.distance(p) <= DESPAWN);
            }
            kept.push((entity, p));
        }
        // Too many: the car farthest from anyone, whose players all have too many.
        let surplus = kept
            .iter()
            .filter(|&&(_, p)| {
                (around.iter().zip(centres))
                    .all(|(&count, c)| c.distance(p) > DESPAWN || count > wanted)
            })
            .max_by(|a, b| nearest(a.1).total_cmp(&nearest(b.1)));
        if around.iter().any(|&count| count > wanted)
            && let Some(&(entity, _)) = surplus
        {
            commands.entity(entity).despawn();
            return false;
        }
        // Too few: one more around the player who has the fewest.
        let Some((lacking, _)) = (around.iter().enumerate())
            .filter(|&(_, &count)| count < wanted)
            .min_by_key(|&(_, &count)| count)
        else {
            return true;
        };
        let center = centres[lacking];

        // A spot on the roads in the ring around that player, out of everyone's sight and
        // clear of every other car.
        let near = if spawner.started {
            SPAWN_NEAR
        } else {
            SPAWN_FIRST
        };
        // On the motorway room for the speed (`SPAWN_TIME`).
        let gap = |i: usize| {
            let (leg, s, _) = spawner.spots[i];
            if network.edges[leg.edge as usize].carriageway {
                SPAWN_GAP.max(SPAWN_TIME * network.limit(leg, s))
            } else {
                SPAWN_GAP
            }
        };
        let taken: Vec<Vec2> = (kept.iter().map(|&(_, p)| p))
            .chain(centres.iter().copied())
            .collect();
        let free: Vec<usize> = (0..spawner.spots.len())
            .filter(|&i| {
                let p = spawner.spots[i].2;
                p.distance(center) < SPAWN_FAR
                    && nearest(p) > near
                    && terrain.inside(p.x, p.y)
                    && taken.iter().all(|t| t.distance(p) > gap(i))
            })
            .collect();
        if free.is_empty() {
            return true;
        }
        let rng = &mut spawner.rng;
        let (leg, s, _) =
            spawner.spots[free[(rng.next() * free.len() as f32) as usize % free.len()]];
        let chassis = rng.pick(catalogue.chassis.iter().map(|chassis| chassis.traffic));
        // Mostly a dull factory paint (any, so that one chassis doesn't make all traffic
        // look alike), now and then one from a paint shop, as players' cars might be.
        let shop = catalogue.shop_paints();
        let factory: Vec<usize> = (0..catalogue.paints.len())
            .filter(|&paint| !catalogue.paints[paint].shop)
            .collect();
        let paint = if rng.next() < PAINTED && !shop.is_empty() {
            shop[(rng.next() * shop.len() as f32) as usize % shop.len()]
        } else if factory.is_empty() {
            catalogue.chassis[chassis].paint
        } else {
            factory[(rng.next() * factory.len() as f32) as usize % factory.len()]
        };
        let temper = Temperament::roll(rng);
        let seed = rng.0;
        let cars = (catalogue, network, terrain);
        let mut car = TrafficCar::new(cars, chassis, paint, leg, s, temper, seed);
        car.id = numbers.take();
        commands.spawn((
            Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
            car,
            self.realm,
        ));
        false
    }
}
