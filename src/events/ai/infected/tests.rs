//! Whole rounds with only AI cars in Gerach's area, driven as the server does.

use std::sync::Mutex;

use super::super::STEP;
use super::super::chase::tests::{Field, One};
use super::super::manoeuvre::{Pose, Shape, touches};
use super::super::net::Pace;
use super::super::roam::tests::village;
use super::super::verge::{drivable, laid};
use super::*;
use crate::car::{Car, CarSetup, DriverInput};
use crate::events::infected::{Area, pick};
use crate::maths;
use crate::road_graph::Leg;

/// The area, on the map.
fn area() -> Area {
    static AREA: std::sync::OnceLock<Area> = std::sync::OnceLock::new();
    AREA.get_or_init(|| {
        let mut events = crate::events::parse(crate::events::LIST).unwrap();
        events.retain(|event| event.area.is_some());
        crate::events::resolve(&mut events, &super::super::tests::with_obstacles()).unwrap();
        events.remove(0).area.unwrap()
    })
    .clone()
}

/// A round in the area.
struct Game {
    field: Field,
    area: Area,
    spread: f32,
}

impl std::ops::Deref for Game {
    type Target = Field;

    fn deref(&self) -> &Field {
        &self.field
    }
}

impl std::ops::DerefMut for Game {
    fn deref_mut(&mut self) -> &mut Field {
        &mut self.field
    }
}

impl Game {
    /// A round of these trims from the parking lot (the first is infected `spread` s on).
    fn new(trims: &[&str], spread: f32, seed: u64) -> Self {
        let (terrain, net) = village();
        let area = area();
        let spots = area.clone();
        let field = Field::new(
            terrain,
            Ground::of(net),
            Rule::Infected { spread },
            (trims, &area.starts),
            seed,
            Box::new(move |at| spots.nearest_spot(at).unwrap()),
        );
        Self {
            field,
            area,
            spread,
        }
    }

    fn step(&mut self) {
        for (i, j) in self.field.step() {
            match (self.all[i].chases, self.all[j].chases) {
                (Some(_), None) => self.infect(j, Some(i)),
                (None, Some(_)) => self.infect(i, Some(j)),
                _ => {}
            }
        }
    }

    /// Plays until everyone's infected or `most` seconds after the first is (`who`, or by lot);
    /// how long after that it ended.
    fn play(&mut self, who: Option<usize>, seed: u64, most: f32) -> Option<f32> {
        while self.time < self.spread {
            self.step();
        }
        let ids: Vec<PlayerId> = (0..self.all.len() as PlayerId).collect();
        let first = who.unwrap_or_else(|| pick(&ids, seed).unwrap() as usize);
        self.infect(first, None);
        let from = self.time;
        while self.time < from + most {
            if self.all.iter().all(|one| one.chases.is_some()) {
                return Some(self.time - from);
            }
            self.step();
        }
        None
    }
}

const CARS: [&str; 8] = [
    "vireo.1-6",
    "shrike.3-6",
    "merrow.r80",
    "tessel.2-0r",
    "harlow.5-0",
    "pipit.1-5",
    "bothy.2-4-awd",
    "aldine.2-0",
];

/// Many whole rounds: how they come out. (`TAG_ROUNDS=n` each, `TAG_CARS=n` only with so many,
/// `TAG_SEED=n` one round only, `TAG_TRACE=steps` prints what each does so often.)
#[test]
#[ignore = "measures whole rounds: minutes"]
fn measure_infected() {
    let number = |name: &str| std::env::var(name).ok().map(|v| v.parse::<u64>().unwrap());
    let rounds = number("TAG_ROUNDS").unwrap_or(6);
    for count in [2usize, 4, 8] {
        if number("TAG_CARS").is_some_and(|n| n != count as u64) {
            continue;
        }
        let seeds: Vec<u64> = match number("TAG_SEED") {
            Some(seed) => vec![seed],
            None => (0..rounds).collect(),
        };
        let next = std::sync::atomic::AtomicUsize::new(0);
        let lines = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..14.min(seeds.len()) {
                scope.spawn(|| {
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&seed) = seeds.get(k) else {
                            return;
                        };
                        let trims: Vec<&str> = (0..count)
                            .map(|i| CARS[(i * 3 + seed as usize) % CARS.len()])
                            .collect();
                        let mut game = Game::new(&trims, 30.0, seed);
                        let over = game.play(None, seed, 300.0);
                        let of = |of: fn(&One) -> u32| game.all.iter().map(of).sum::<u32>();
                        let fled: f32 = (game.all.iter())
                            .map(|one| one.chases.unwrap_or(game.time) - game.spread)
                            .sum();
                        let counts = [
                            of(|one| one.dead_ends),
                            of(|one| u32::from(one.caught_there)),
                            of(|one| u32::from(one.by.is_some())),
                            of(|one| one.offs.iter().sum()),
                            fled as u32,
                        ];
                        let line = (seed, over, summary(&game), counts);
                        lines.lock().unwrap().push(line);
                    }
                });
            }
        });
        let mut lines = lines.into_inner().unwrap();
        lines.sort_by_key(|line| line.0);
        let won = lines.iter().filter(|line| line.1.is_none()).count();
        let sum = |k: usize| lines.iter().map(|line| line.3[k]).sum::<u32>();
        println!(
            "== {count} cars, {} rounds: the clean won {won}; {} times into a dead end, {} caught there of {} \
             caught, off the road {} times, clean for {} s in all",
            lines.len(),
            sum(0),
            sum(1),
            sum(2),
            sum(3),
            sum(4),
        );
        for (seed, over, summary, _) in lines {
            println!("round {seed}: over {over:.0?} {summary}");
        }
    }
}

fn summary(game: &Game) -> String {
    let mut caught: Vec<f32> = (game.all.iter())
        .filter(|one| one.by.is_some())
        .map(|one| one.chases.unwrap() - game.spread)
        .collect();
    caught.sort_by(f32::total_cmp);
    format!(
        "caught at {caught:.0?}, {}",
        super::super::chase::tests::summary(game)
    )
}

/// One against another, and one clean against three: a chaser quicker and slower than who it's
/// after. (`TAG_ROUNDS=n` each, `TAG_CHASE` part of one's name, `TAG_SEED`, `TAG_TRACE`.)
#[test]
#[ignore = "measures whole rounds: minutes"]
fn measure_chases() {
    let rounds: u64 = std::env::var("TAG_ROUNDS").map_or(6, |v| v.parse().unwrap());
    let only: Option<u64> = std::env::var("TAG_SEED").ok().map(|v| v.parse().unwrap());
    let which = std::env::var("TAG_CHASE").unwrap_or_default();
    let chases: [(&str, &[&str]); 5] = [
        ("equal", &["vireo.2-0", "vireo.2-0"]),
        ("a quicker chaser", &["pipit.1-5", "shrike.3-7-tt"]),
        ("a slower chaser", &["shrike.3-7-tt", "pipit.1-5"]),
        (
            "three after one",
            &["vireo.2-0", "vireo.2-0", "vireo.2-0", "vireo.2-0"],
        ),
        ("a van after a roadster", &["merrow.r80", "bothy.2-4-awd"]),
    ];
    for (what, trims) in chases.into_iter().filter(|chase| chase.0.contains(&which)) {
        let lines = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for seed in only.map_or(0..rounds, |seed| seed..seed + 1) {
                let lines = &lines;
                scope.spawn(move || {
                    let mut game = Game::new(trims, 30.0, seed);
                    // (From elsewhere each time.)
                    for i in 0..trims.len() {
                        let n = game.area.spots.len();
                        let spot = game.area.spots[(seed as usize * 37 + i * 101 + 11) % n];
                        game.puts(i, spot);
                    }
                    while game.time < game.spread {
                        game.step();
                    }
                    for i in 2..trims.len() {
                        game.infect(i, None);
                    }
                    let over = game.play(Some(1), seed, 300.0);
                    lines.lock().unwrap().push((seed, over, summary(&game)));
                });
            }
        });
        let mut lines = lines.into_inner().unwrap();
        lines.sort_by_key(|line| line.0);
        let times: Vec<Option<i32>> = lines.iter().map(|l| l.1.map(|t| t as i32)).collect();
        println!("== {what}: caught after {times:?}");
        for (seed, _, summary) in lines {
            println!("{what} {seed}: {summary}");
        }
    }
}

/// How a chaser gets a player's car that stands there: when (s).
fn caught_standing(at: (Vec2, f32), from: (Vec2, f32)) -> f32 {
    let mut game = Game::new(&["vireo.1-6", "vireo.2-0"], 1.0, 1);
    game.stands(0, at);
    game.puts(1, from);
    let over = game.play(Some(1), 0, 90.0);
    let far = at.0.distance(from.0);
    println!(
        "{:.0} from {far:.0} m off: {over:.0?} {}",
        at.0,
        summary(&game)
    );
    assert_eq!(game.all[1].cuts, 0, "it wrecked itself");
    over.unwrap_or_else(|| {
        panic!(
            "not caught at {}: {:.1}",
            at.0, game.all[1].car.body.position
        )
    })
}

/// A player's car standing on the parking lot is driven to and touched, not circled.
#[test]
fn a_car_on_the_lot_is_caught() {
    let area = area();
    let at = area.starts[3];
    let from = (area.spots.iter().copied())
        .find(|(p, _)| (150.0..250.0).contains(&p.distance(at.0)))
        .unwrap();
    assert!(caught_standing(at, from) < 60.0);
}

/// Beside a road, off its edge, too.
#[test]
fn a_car_beside_the_road_is_caught() {
    let (terrain, net) = village();
    let area = area();
    // (By places along the roads: where a car stands clear on grass by so much.)
    let beside = |off: f32| {
        (area.spots.iter().copied()).find_map(|(p, yaw)| {
            let on = net.nearest(p)?;
            let way = net.graph.stretches[on.on.stretch as usize].way(on.on.s);
            let at = net.point(on.on) + way.perp() * (on.width / 2.0 + off);
            let ground = terrain.ground(at.x, at.y, f32::INFINITY);
            let road = net.height(on.on);
            let shape = Shape::of(&CarSetup::named("vireo.1-6"), 0.0);
            let fits = (0..=8).all(|k| {
                let p = net.point(on.on).lerp(at, k as f32 / 8.0);
                let ground = terrain.ground(p.x, p.y, road + 0.5);
                drivable(ground.surface)
                    && (ground.height - road).abs() < 0.8
                    && !touches(&net, &shape, (p - way * shape.ahead, way), road + 0.5)
            });
            (fits && !laid(ground.surface)).then_some((at, yaw))
        })
    };
    for off in [3.0, 7.0] {
        let at = beside(off).expect("no such place");
        let from = (area.spots.iter().copied())
            .find(|(p, _)| (150.0..250.0).contains(&p.distance(at.0)))
            .unwrap();
        assert!(caught_standing(at, from) < 60.0);
    }
}

/// A round of four: they leave the lot, and nobody leaves the area.
#[test]
fn no_ai_car_leaves_the_area() {
    let mut game = Game::new(&CARS[..4], 20.0, 3);
    let inside = |game: &Game| {
        for one in &game.all {
            let p = one.car.body.position.xz();
            assert!(game.area.contains(p), "{} at {p}", one.name);
        }
    };
    let begins: Vec<Vec2> = (game.all.iter())
        .map(|one| one.car.body.position.xz())
        .collect();
    while game.time < 20.0 {
        game.step();
        inside(&game);
    }
    for (one, begins) in game.all.iter().zip(begins) {
        let far = one.car.body.position.xz().distance(begins);
        assert!(far > 30.0, "{} got {far} m away", one.name);
    }
    game.infect(0, None);
    while game.time < 80.0 {
        game.step();
        inside(&game);
    }
}

/// An infected car behind it, a clean one never turns into a dead end where there's another way on.
#[test]
fn a_clean_car_keeps_out_of_dead_ends() {
    let (_, net) = village();
    let area = area();
    // Coming to junctions with both.
    let places: Vec<(usize, usize)> = (area.spots.iter().enumerate())
        .filter_map(|(i, &(at, _))| {
            let on = net.nearest(at)?.on;
            let length = net.graph.stretches[on.stretch as usize].length();
            let ground = Ground::of(net.clone());
            let leads = |next: Leg| ground.leads_on[next.stretch as usize];
            [true, false].into_iter().find_map(|forward| {
                let stretch = on.stretch;
                let leg = Leg { stretch, forward };
                let left = if forward { length - on.s } else { on.s };
                let both = net.onwards(leg).any(leads) && net.onwards(leg).any(|n| !leads(n));
                // (Another spot behind it for the one after it.)
                let way = net.way(leg, on.s);
                let behind = (area.spots.iter()).position(|(p, _)| {
                    let to = *p - at;
                    (30.0..60.0).contains(&to.length()) && to.dot(way) < -0.9 * to.length()
                })?;
                (leads(leg) && both && (25.0..120.0).contains(&left)).then_some((i, behind))
            })
        })
        .collect();
    let some: Vec<(usize, usize)> = (places.iter().copied())
        .step_by((places.len() / 4).max(1))
        .take(4)
        .collect();
    println!("{} such places", places.len());
    assert_eq!(some.len(), 4);
    super::super::roam::tests::in_parallel(&some, |&(at, behind)| {
        let mut game = Game::new(&["vireo.1-6", "vireo.1-6"], 0.0, at as u64);
        let (from, to) = (area.spots[behind].0, area.spots[at].0);
        let way = (to - from).normalize();
        let yaw = maths::atan2(-way.x, -way.y);
        game.puts(0, (from, yaw));
        game.puts(1, (to, yaw));
        game.infect(0, None);
        while game.time < 25.0 && game.all[1].chases.is_none() {
            game.step();
            assert_eq!(game.all[1].dead_ends, 0, "into a dead end from {to}");
        }
    });
}

/// There's a way out of every start spot for cars low and high, with nobody else there.
#[test]
fn every_start_spot_has_a_way_out() {
    use super::super::manoeuvre::{entries, plan};
    let (terrain, net) = village();
    let area = area();
    let goal = area.spots[40].0;
    for trim in ["merrow.r80", "harlow.5-0"] {
        let setup = CarSetup::named(trim);
        let pace = Pace::new(&net, &setup, 0.96, 0.0);
        let to = entries(&net, goal, pace.turns.half_width);
        let to = super::super::net::ToPlace::new(&net, &pace, goal, to);
        let shape = Shape::of(&setup, 0.0);
        for (i, &(at, yaw)) in area.starts.iter().enumerate() {
            let car = Car::spawn_at(setup.clone(), &terrain, at.x, at.y, yaw);
            let pose = Pose::of(&car);
            let moves = plan(&net, (&pace, &to), (&pose, &shape), &[], &[], None);
            assert!(moves.is_some(), "{trim} at start {i}, {at}");
        }
    }
}

/// Where R and the fence put a car, the lowest one gets away again.
#[test]
fn a_low_car_gets_away_from_every_road_spot() {
    let (terrain, _) = village();
    let setup = CarSetup::named("shrike.3-7-tt");
    let mut hung = Vec::new();
    for (at, yaw) in area().spots {
        let gets_away = [1, -1].into_iter().any(|gear| {
            let mut car = Car::spawn_at(setup.clone(), &terrain, at.x, at.y, yaw);
            car.parking_brake = false;
            (0..480).any(|step| {
                let to_go = gear - car.drivetrain.selected_gear().signum();
                let shift = if step % 30 == 0 { to_go.signum() } else { 0 };
                let mut input = DriverInput::for_car(&car).shifting(shift);
                input.throttle = if step < 90 { 0.0 } else { 0.35 };
                input.traction_control = true;
                car.drive(&input, STEP);
                crate::sim::step_car_in(&mut car, &terrain, None, crate::sim::Air::CLEAR, STEP);
                car.body.position.xz().distance(at) > 3.0
            })
        });
        if !gets_away {
            hung.push(at);
        }
    }
    assert!(hung.is_empty(), "{hung:?}");
}

/// A low car that hangs in a junction, on a crest, is put back before it by the helicopter: it
/// goes another way then.
#[test]
fn it_does_not_hang_twice_in_the_same_junction() {
    let mut game = Game::new(&["pipit.1-5", "shrike.3-7-tt"], 300.0, 0);
    let from = game.area.nearest_spot(Vec2::new(-2823.0, -1860.0)).unwrap();
    game.puts(1, from);
    let mut farthest = 0.0f32;
    while game.time < 55.0 {
        game.step();
        farthest = farthest.max(game.all[1].car.body.position.xz().distance(from.0));
    }
    println!("{} rescues, {farthest:.0} m", game.all[1].rescues);
    assert!(game.all[1].rescues <= 1 && farthest > 30.0);
}
