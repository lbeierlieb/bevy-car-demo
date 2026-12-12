//! Cars coming and going out of sight around the players: where they may appear
//! (`Spawner`) and the system that spawns and despawns them (`populate`), keeping the
//! cars around each player near what the roads around them want (`density.rs`).

use super::*;
use crate::net::daytime::Daytime;

/// The spots are kept in square cells this wide, to find those near a point (m).
const CELL: f32 = 200.0;

/// Where cars may appear, and how many each place wants.
#[derive(Resource)]
pub(super) struct Spawner {
    /// (leg, distance along its lane, position) every `SPAWN_STEP` along the roads the
    /// way they may be driven (not two-way single-lane ones, nor between them and their
    /// waiting lines: someone may be coming the other way; nor stranded legs,
    /// `Network::stranded`).
    pub(super) spots: Vec<(Leg, f32, Vec2)>,
    /// Each spot's kind of road, and the cars its `SPAWN_STEP` of road wants at the day's
    /// level (its kind's `per_km` times the lanes there its way).
    busy: Vec<Busy>,
    pub(super) wants: Vec<f32>,
    /// The spots in each `CELL`.
    cells: HashMap<(i32, i32), Vec<u32>>,
    rng: Rng,
    /// The chance a car appearing on a country road is a tractor (`TRACTOR_SHARE`; with
    /// the screenshots' `TRACTORS`, every one).
    pub(super) tractor_share: f32,
    /// A field tractor works round every player as soon as it may (`fields::due` aside:
    /// the screenshots' `TRACTORS`, tests).
    pub(super) fields_always: bool,
    /// The plots found by spots (`fields::plot`), and when it last looked for one (s).
    plots: HashMap<u32, Option<fields::Plot>>,
    fields_tried: f64,
    /// The map's fences, for the plots (built the first time one's looked for).
    fences: Option<fields::FenceGrid>,
    /// A car breaks down round a player whenever none is (`breakdown.rs`; `due` aside: the
    /// screenshots' `BREAKDOWNS`, tests); when it last tried, and the window one last
    /// broke down in.
    pub(super) breakdowns_always: bool,
    breakdowns_tried: f64,
    broke: Option<u32>,
    /// The first cars may appear nearer, before anything is seen.
    started: bool,
}

impl Spawner {
    /// With the map's fences sorted for the field tractors' plots (else sorted the first
    /// time one's looked for).
    pub(super) fn with_fences(mut self, terrain: &Terrain) -> Self {
        self.fences = Some(fields::FenceGrid::new(terrain));
        self
    }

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
                if !network.legal(leg) || network.stranded.contains(&leg) {
                    continue;
                }
                let lane = network.lane(leg);
                // Behind the line where a slip road joins a carriageway with no merge lane
                // (`motorway::join`): a car there gives way, one past it wouldn't.
                let line = (network.next(leg))
                    .find_map(|next| motorway::join_line(network, leg, next))
                    .map(|line| (line - JOIN_SPAWN).max(0.0));
                let end = line.map_or(lane.length(), |line| line + 0.1);
                let mut s = line.map_or(SPAWN_STEP / 2.0, |line| line.min(SPAWN_STEP / 2.0));
                while s < end {
                    if !near_narrow(lane.point(s)) {
                        spots.push((leg, s, lane.point(s)));
                    }
                    s += SPAWN_STEP;
                }
            }
        }
        let busy: Vec<Busy> = (spots.iter())
            .map(|&(leg, ..)| Busy::of(&edges[leg.edge as usize]))
            .collect();
        let wants = (spots.iter().zip(&busy))
            .map(|(&(leg, s, _), &busy)| {
                let lanes = 1 + network.across(leg, s).left;
                busy.per_km() * f32::from(lanes) * SPAWN_STEP / 1000.0
            })
            .collect();
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, &(.., p)) in spots.iter().enumerate() {
            cells.entry(cell(p)).or_default().push(i as u32);
        }
        Self {
            spots,
            busy,
            wants,
            cells,
            rng: Rng(0x2545_f491_4f6c_dd1d),
            tractor_share: if cfg!(feature = "shot") && std::env::var("TRACTORS").is_ok() {
                1.0
            } else {
                TRACTOR_SHARE
            },
            fields_always: cfg!(feature = "shot") && std::env::var("TRACTORS").is_ok(),
            plots: HashMap::new(),
            fields_tried: f64::NEG_INFINITY,
            fences: None,
            breakdowns_always: cfg!(feature = "shot") && std::env::var("BREAKDOWNS").is_ok(),
            breakdowns_tried: f64::NEG_INFINITY,
            broke: None,
            started: false,
        }
    }

    /// The spots within `reach` of `p`.
    fn near(&self, p: Vec2, reach: f32) -> impl Iterator<Item = usize> + '_ {
        let (low, high) = (cell(p - reach), cell(p + reach));
        (low.0..=high.0)
            .flat_map(move |x| (low.1..=high.1).map(move |z| (x, z)))
            .filter_map(|key| self.cells.get(&key))
            .flatten()
            .map(|&i| i as usize)
            .filter(move |&i| self.spots[i].2.distance(p) <= reach)
    }

    /// How many cars of each kind of road the roads within `DESPAWN` of `p` want at
    /// `levels` (the day's, per kind).
    pub(super) fn wanted(
        &self,
        p: Vec2,
        levels: &[f32; Busy::ALL.len()],
    ) -> [f32; Busy::ALL.len()] {
        let mut wanted = [0.0; Busy::ALL.len()];
        for i in self.near(p, DESPAWN) {
            let busy = self.busy[i] as usize;
            wanted[busy] += self.wants[i] * levels[busy];
        }
        wanted
    }
}

fn cell(p: Vec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

/// The day's level per kind of road at `daytime` (1 without a clock).
pub(super) fn levels(daytime: Option<&Daytime>) -> [f32; Busy::ALL.len()] {
    Busy::ALL.map(|busy| daytime.map_or(1.0, |d| level(d.hour(), busy)))
}

/// Keeps the cars around each player near what the roads around them want
/// (`Spawner::wanted` at the day's levels by the server's clock), at most what's asked
/// for (`Traffic::cars_in`): new ones appear out of everyone's sight on the roads around
/// the player lacking the most, on the kind of road lacking the most; ones left far
/// behind by everyone go (and when there are too many, the one farthest from anyone,
/// among those only near players with too many). Players near each other share the cars
/// around them, so the traffic is as dense where many drive as where one does. Each realm
/// has traffic of its own, around its own players.
#[allow(clippy::too_many_arguments)]
pub(super) fn populate(
    mut commands: Commands,
    traffic: Res<Traffic>,
    daytime: Option<Res<Daytime>>,
    network: Res<Network>,
    terrain: Res<Terrain>,
    mut spawner: ResMut<Spawner>,
    mut numbers: ResMut<CarNumbers>,
    catalogue: Res<Current>,
    players: Query<(&Transform, Option<&Realm>), With<Anchor>>,
    others: Query<(Entity, &TrafficCar, Option<&Realm>)>,
    time: Res<Time<Real>>,
    #[cfg(any(test, not(target_arch = "wasm32")))] load: Option<ResMut<crate::net::server::Load>>,
) {
    #[cfg(any(test, not(target_arch = "wasm32")))]
    let begun = std::time::Instant::now();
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
    let levels = levels(daytime.as_deref());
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
            most: traffic.cars_in(realm),
            levels,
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
        let now = time.elapsed_secs_f64();
        if around.most > 0 && now >= spawner.fields_tried + fields::FIELD_TRIES {
            let hour = daytime.as_deref().map(|d| d.hour());
            around.work_fields(
                &mut commands,
                (&network, &terrain),
                &mut spawner,
                &mut numbers,
                (now, hour),
            );
        }
        // Now and then a car broken down on the motorway's hard shoulder.
        if around.most > 0 && now >= spawner.breakdowns_tried + breakdown::TRIES {
            spawner.breakdowns_tried = now;
            let window = breakdown::due(now).filter(|&w| spawner.broke != Some(w));
            if (spawner.breakdowns_always || window.is_some())
                && around.break_down(
                    &mut commands,
                    (&catalogue, &network, &terrain),
                    &mut spawner,
                    &mut numbers,
                )
            {
                spawner.broke = window.or(spawner.broke);
            }
        }
    }
    spawner.started |= started && !players.is_empty();
    #[cfg(any(test, not(target_arch = "wasm32")))]
    if let Some(mut load) = load {
        let spent = begun.elapsed();
        load.add(|costs| costs.spawning += spent);
    }
}

/// The players of a realm, and its traffic.
struct Around<'a> {
    realm: Realm,
    /// The most cars each player may have around them.
    most: usize,
    /// The day's level per kind of road.
    levels: [f32; Busy::ALL.len()],
    centres: &'a [Vec2],
    cars: &'a [(Entity, &'a TrafficCar)],
}

/// How many cars around a player the roads want, at most `most`: per kind of road (scaled
/// down to `most` together), and all told.
pub(super) fn wanted_around(
    spawner: &Spawner,
    p: Vec2,
    levels: &[f32; Busy::ALL.len()],
    most: usize,
) -> ([f32; Busy::ALL.len()], usize) {
    let mut wanted = spawner.wanted(p, levels);
    let all: f32 = wanted.iter().sum();
    if all > most as f32 {
        for w in &mut wanted {
            *w *= most as f32 / all;
        }
    }
    (wanted, (all.round() as usize).min(most))
}

impl Around<'_> {
    /// Spawns or despawns a car, if any needs to, and says whether every player had
    /// what they want or no room for more (the start is over).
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
        let nearest =
            |p: Vec2| (centres.iter().map(|c| c.distance(p))).fold(f32::INFINITY, f32::min);
        let wanted: Vec<_> = (centres.iter())
            .map(|&c| wanted_around(spawner, c, &self.levels, self.most))
            .collect();
        // The cars that stay, and how many are around each player, all told and driving
        // on each kind of road.
        let mut kept = Vec::new();
        let mut around = vec![0; centres.len()];
        let mut by_kind = vec![[0usize; Busy::ALL.len()]; centres.len()];
        let mut lorries = vec![0usize; centres.len()];
        let mut tractors = vec![0usize; centres.len()];
        for &(entity, car) in self.cars {
            let p = car.body.position.xz();
            let reach = if car.driver.is_some() || car.work.is_some() || car.broken {
                DESPAWN
            } else {
                DESPAWN_CRASHED
            };
            if nearest(p) > reach {
                commands.entity(entity).despawn();
                continue;
            }
            // (A field tractor isn't on the roads: `work_fields`; nor one broken down on the
            // shoulder: `break_down`.)
            if car.work.is_some() || car.broken {
                continue;
            }
            let busy = (car.driver.as_ref())
                .and_then(|driver| driver.route.front())
                .map(|leg| Busy::of(&network.edges[leg.edge as usize]));
            for (i, c) in centres.iter().enumerate() {
                if c.distance(p) <= DESPAWN {
                    around[i] += 1;
                    if let Some(busy) = busy {
                        by_kind[i][busy as usize] += 1;
                    }
                    lorries[i] += usize::from(car.kind == Kind::Lorry);
                    tractors[i] += usize::from(car.kind == Kind::Tractor);
                }
            }
            kept.push((entity, p));
        }
        // Too many (past a little slack, so a player moving on doesn't make cars go and
        // come): the car farthest from anyone, whose players all have too many.
        let over = |i: usize| around[i] > wanted[i].1 + wanted[i].1 / SLACK;
        let surplus = kept
            .iter()
            .filter(|&&(_, p)| {
                (centres.iter().enumerate()).all(|(i, c)| c.distance(p) > DESPAWN || over(i))
            })
            .max_by(|a, b| nearest(a.1).total_cmp(&nearest(b.1)));
        if (0..centres.len()).any(over)
            && let Some(&(entity, _)) = surplus
        {
            commands.entity(entity).despawn();
            return false;
        }
        // Too few: one more around the player who lacks the most.
        let Some(lacking) = (0..centres.len())
            .filter(|&i| around[i] < wanted[i].1)
            .max_by_key(|&i| wanted[i].1 - around[i])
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
        let free: Vec<usize> = (spawner.near(center, SPAWN_FAR))
            .filter(|&i| {
                let p = spawner.spots[i].2;
                spawner.wants[i] > 0.0
                    && nearest(p) > near
                    && terrain.inside(p.x, p.y)
                    && taken.iter().all(|t| t.distance(p) > gap(i))
            })
            .collect();
        // On the kind of road that lacks the most and has room, else any.
        let lacks =
            |busy: Busy| wanted[lacking].0[busy as usize] - by_kind[lacking][busy as usize] as f32;
        let kind = (free.iter().map(|&i| spawner.busy[i]))
            .filter(|&busy| lacks(busy) > 0.0)
            .max_by(|&a, &b| lacks(a).total_cmp(&lacks(b)));
        let free: Vec<usize> = match kind {
            Some(kind) => free
                .into_iter()
                .filter(|&i| spawner.busy[i] == kind)
                .collect(),
            None => free,
        };
        if free.is_empty() {
            return true;
        }
        let rng = &mut spawner.rng;
        let spot = free[rng.pick(free.iter().map(|&i| spawner.wants[i]))];
        let (leg, s, _) = spawner.spots[spot];
        // On a carriageway a lorry, while they're fewer than their share of the
        // motorway's cars there.
        let motorway = Busy::Motorway as usize;
        if spawner.busy[spot] == Busy::Motorway
            && (lorries[lacking] as f32) < LORRY_SHARE * wanted[lacking].0[motorway]
        {
            let mut car = TrafficCar::lorry((network, terrain), leg, s, rng);
            car.id = numbers.take();
            commands.spawn((
                Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
                car,
                self.realm,
            ));
            return false;
        }
        // On a country road with fields beside it now and then a tractor (by a hash, so
        // the cars' rolls stay as they were), while there are fewer than `ROAD_TRACTORS`
        // round the player.
        let country = matches!(
            spawner.busy[spot],
            Busy::Secondary | Busy::Tertiary | Busy::Unclassified
        );
        if country
            && tractors[lacking] < ROAD_TRACTORS
            && crate::terrain::hash((rng.0 ^ rng.0 >> 32) as u32 ^ spot as u32)
                < spawner.tractor_share
            && tractor::among_fields(terrain, spawner.spots[spot].2, {
                let lane = network.lane(leg);
                lane.direction(s)
            })
        {
            let mut car = TrafficCar::tractor((network, terrain), (leg, s), false, rng);
            car.id = numbers.take();
            commands.spawn((
                Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
                car,
                self.realm,
            ));
            return false;
        }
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

impl Around<'_> {
    /// Field tractors (`fields.rs`): round a player for whom one is due (`fields::due`, by
    /// the time `now`, the server's `hour`) with none working round them, one starts on a
    /// plot by a spot in the ring cars appear in, out of everyone's sight.
    fn work_fields(
        &self,
        commands: &mut Commands,
        (network, terrain): (&Network, &Terrain),
        spawner: &mut Spawner,
        numbers: &mut CarNumbers,
        (now, hour): (f64, Option<f64>),
    ) {
        spawner.fields_tried = now;
        let centres = self.centres;
        let nearest =
            |p: Vec2| (centres.iter().map(|c| c.distance(p))).fold(f32::INFINITY, f32::min);
        let Some(&center) = centres.iter().find(|&&c| {
            let cell = (
                (c / 1000.0).floor().as_ivec2().x,
                (c / 1000.0).floor().as_ivec2().y,
            );
            (spawner.fields_always || fields::due(now, cell, hour))
                && !(self.cars.iter()).any(|(_, car)| {
                    car.work.is_some() && car.body.position.xz().distance(c) <= DESPAWN
                })
        }) else {
            return;
        };
        // The spots in the ring, their plots found once each (a few new ones a try).
        let fences = (spawner.fences.take()).unwrap_or_else(|| fields::FenceGrid::new(terrain));
        let mut new = 0;
        let mut plots = Vec::new();
        let ring: Vec<usize> = (spawner.near(center, SPAWN_FAR))
            .filter(|&i| nearest(spawner.spots[i].2) > SPAWN_NEAR)
            .collect();
        for i in ring {
            let plot = match spawner.plots.get(&(i as u32)) {
                Some(plot) => *plot,
                None if new < 40 => {
                    new += 1;
                    let (leg, s, _) = spawner.spots[i];
                    let plot = fields::plot(network, terrain, &fences, leg, s);
                    spawner.plots.insert(i as u32, plot);
                    plot
                }
                None => continue,
            };
            if let Some(plot) = plot.filter(|plot| {
                let middle = plot.middle();
                nearest(middle) > SPAWN_NEAR
                    && (self.cars.iter()).all(|(_, car)| {
                        car.work
                            .as_ref()
                            .is_none_or(|w| w.plot.middle().distance(middle) > 100.0)
                    })
            }) {
                plots.push(plot);
            }
        }
        spawner.fences = Some(fences);
        if plots.is_empty() {
            return;
        }
        // (By a hash, so the cars' rolls stay as they were.)
        let roll =
            |k: u32| crate::terrain::hash(spawner.rng.0 as u32 ^ k.wrapping_mul(0x2c1b_3c6d));
        let plot = plots[((roll(1) * plots.len() as f32) as usize).min(plots.len() - 1)];
        let first = ((roll(2) * (plot.strips / 2) as f32) as usize).min(plot.strips - 1);
        let mut rng = Rng(spawner.rng.0 ^ 0x5bd1_e995 | 1);
        let mut car = TrafficCar::field_tractor((network, terrain), plot, first, &mut rng);
        car.id = numbers.take();
        commands.spawn((
            Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
            car,
            self.realm,
        ));
    }
}

impl Around<'_> {
    /// A car broken down on the motorway's hard shoulder (`breakdown.rs`) round the first
    /// player with none round them and a carriageway in the ring cars appear in, out of
    /// everyone's sight. Whether one did.
    fn break_down(
        &self,
        commands: &mut Commands,
        (catalogue, network, terrain): (&Shared, &Network, &Terrain),
        spawner: &mut Spawner,
        numbers: &mut CarNumbers,
    ) -> bool {
        let centres = self.centres;
        let nearest =
            |p: Vec2| (centres.iter().map(|c| c.distance(p))).fold(f32::INFINITY, f32::min);
        // (By a hash, so the cars' rolls stay as they were.)
        let mut rng = Rng(spawner.rng.0 ^ 0x9e37_79b9_7f4a_7c15 | 1);
        for &center in centres {
            if (self.cars.iter())
                .any(|(_, car)| car.broken && car.body.position.xz().distance(center) <= DESPAWN)
            {
                continue;
            }
            let ring: Vec<usize> = (spawner.near(center, SPAWN_FAR))
                .filter(|&i| {
                    let (leg, s, p) = spawner.spots[i];
                    spawner.busy[i] == Busy::Motorway
                        && nearest(p) > SPAWN_NEAR
                        && breakdown::may(network, leg, s)
                })
                .collect();
            for _ in 0..ring.len().min(4) {
                let i = ring[((rng.next() * ring.len() as f32) as usize).min(ring.len() - 1)];
                let (leg, s, _) = spawner.spots[i];
                let Some(place) = breakdown::place((network, terrain), leg, s)
                    .filter(|&(p, _)| nearest(p) > SPAWN_NEAR)
                else {
                    continue;
                };
                let chassis = rng.pick(catalogue.chassis.iter().map(|chassis| chassis.traffic));
                let factory: Vec<usize> = (0..catalogue.paints.len())
                    .filter(|&paint| !catalogue.paints[paint].shop)
                    .collect();
                let paint = if factory.is_empty() {
                    catalogue.chassis[chassis].paint
                } else {
                    factory[(rng.next() * factory.len() as f32) as usize % factory.len()]
                };
                let mut car =
                    TrafficCar::broken_down((catalogue, terrain), (chassis, paint), place);
                car.id = numbers.take();
                commands.spawn((
                    Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
                    car,
                    self.realm,
                ));
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
impl Spawner {
    /// The km of `busy` roads' lanes within `DESPAWN` of `p`, by their spots.
    pub(super) fn near_km(&self, p: Vec2, busy: Busy) -> f32 {
        self.near(p, DESPAWN)
            .filter(|&i| self.busy[i] == busy)
            .count() as f32
            * SPAWN_STEP
            / 1000.0
    }
}
