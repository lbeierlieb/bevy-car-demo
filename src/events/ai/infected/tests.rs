//! Whole rounds with only AI cars in Gerach's area, driven as the server does.

use std::time::{Duration, Instant};

use super::super::roam::tests::village;
use super::*;
use crate::car::{Button, ResetRule};
use crate::events::infected::{Area, pick};
use crate::heli::rescue::{Rescue, fly};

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

struct One {
    name: String,
    car: Car,
    player: Player,
    rescue: Rescue,
    infected: Option<f32>,
    /// By whom.
    by: Option<usize>,
    /// How often: called the helicopter, its engine cut by a crash, a run of touches with what
    /// stands there (and how long ago the last, s), gone straight at a car.
    rescues: u32,
    cuts: u32,
    touches: u32,
    touched: f32,
    rams: u32,
    running: bool,
    /// Not an AI car: it stands where it is with its brakes on.
    still: bool,
    /// Standing though it wants to go somewhere (s, in a row, and at most).
    stood: f32,
    longest: f32,
}

struct Game {
    terrain: Terrain,
    area: Area,
    mind: Shared,
    all: Vec<One>,
    time: f32,
    spread: f32,
    resets: bool,
    steps: u64,
    /// What a step's thinking took, each (with the desk's work, inline), and the mind's thoughts
    /// alone.
    thought: Vec<Duration>,
    minded: Vec<Duration>,
    /// How long chasers were close behind each other after the same car, and all chasing (s).
    in_line: f32,
    chasing: f32,
}

impl Game {
    /// A round of these trims from the parking lot (the first is infected `spread` s on).
    fn new(trims: &[&str], spread: f32, seed: u64) -> Self {
        let (terrain, net) = village();
        let area = area();
        let ground = Ground {
            leads_on: Arc::new(net.leading_on()),
            net,
        };
        // (On threads as on a server: what's left is what a step costs, but no run repeats.)
        let desk = if std::env::var("TAG_THREADS").is_ok() {
            Desk::threads(2)
        } else {
            Desk::here()
        };
        let mind = Arc::new(Mutex::new(Mind::new(ground, desk, spread)));
        let all = (trims.iter().enumerate())
            .map(|(i, trim)| {
                let (at, yaw) = area.starts[i];
                let mut car = Car::spawn_at(CarSetup::named(trim), &terrain, at.x, at.y, yaw);
                car.parking_brake = false;
                let (skill, _) = super::super::skill(super::super::BEST, seed, i);
                One {
                    name: format!("#{i} {trim}"),
                    car,
                    player: Player::new(i as PlayerId, mind.clone(), skill),
                    rescue: default(),
                    infected: None,
                    by: None,
                    rescues: 0,
                    cuts: 0,
                    touches: 0,
                    touched: -10.0,
                    rams: 0,
                    running: true,
                    still: false,
                    stood: 0.0,
                    longest: 0.0,
                }
            })
            .collect();
        Self {
            terrain,
            area,
            mind,
            all,
            time: 0.0,
            spread,
            resets: true,
            steps: 0,
            thought: Vec::new(),
            minded: Vec::new(),
            in_line: 0.0,
            chasing: 0.0,
        }
    }

    /// The car `i` is a player's standing there.
    fn stands(&mut self, i: usize, (at, yaw): (Vec2, f32)) {
        let one = &mut self.all[i];
        one.still = true;
        one.car = Car::spawn_at(one.car.setup.clone(), &self.terrain, at.x, at.y, yaw);
    }

    /// The car `i` is there as the round begins.
    fn puts(&mut self, i: usize, (at, yaw): (Vec2, f32)) {
        self.stands(i, (at, yaw));
        self.all[i].still = false;
        self.all[i].car.parking_brake = false;
    }

    fn infect(&mut self, i: usize, by: Option<usize>) {
        self.all[i].infected = Some(self.time);
        self.all[i].by = by;
        if let Some(by) = by
            && std::env::var("TAG_TRACE").is_ok()
        {
            println!(
                "TAG {:.1} s: {} by {}",
                self.time, self.all[i].name, self.all[by].name
            );
        }
    }

    fn step(&mut self) {
        let started = Instant::now();
        let seen: Vec<Seen> = (self.all.iter().enumerate())
            .map(|(i, one)| Seen {
                id: i as PlayerId,
                infected: one.infected.is_some(),
                ai: !one.still,
                car: Other::of(&one.car.body, &one.car.setup.hull),
                height: one.car.body.position.y,
            })
            .collect();
        self.mind
            .lock()
            .unwrap()
            .see((seen.iter().zip(&self.all)).map(|(seen, one)| (*seen, &one.car.setup, 0.0)));
        self.minded.push(started.elapsed());
        let mut inputs = Vec::new();
        for one in &mut self.all {
            if one.still {
                inputs.push(DriverInput {
                    brake: 1.0,
                    ..DriverInput::for_car(&one.car)
                });
                continue;
            }
            let sense = Sense {
                others: &[],
                resets: self.resets,
                taken: one.rescue.has_car(),
                now: 0.0,
                terrain: None,
            };
            let was = one.player.ramming;
            inputs.push(one.player.drive(&mut one.car, &sense));
            one.rams += u32::from(one.player.ramming && !was);
        }
        self.thought.push(started.elapsed());
        self.watch(&seen);
        for (one, input) in self.all.iter_mut().zip(inputs) {
            if one.car.pressed(&input).any(Button::Reset) && !one.rescue.busy() {
                let (at, yaw) = (self.area)
                    .nearest_spot(one.car.body.position.xz())
                    .unwrap();
                let rule = ResetRule::Spot(at, yaw);
                one.rescue.press(rule, &one.car, &self.terrain, self.steps);
                one.rescues += 1;
            }
            let input = DriverInput {
                away: one.rescue.has_car(),
                ..input
            };
            one.car.drive(&input, STEP);
            let air = crate::sim::Air::CLEAR;
            crate::sim::step_car_in(&mut one.car, &self.terrain, None, air, STEP);
        }
        for i in 0..self.all.len() {
            for j in i + 1..self.all.len() {
                let (a, b) = self.all.split_at_mut(j);
                let (a, b) = (&mut a[i], &mut b[0]);
                if a.rescue.has_car() || b.rescue.has_car() {
                    continue;
                }
                if crate::sim::collide_cars(&mut a.car, &mut b.car, STEP) {
                    match (a.infected, b.infected) {
                        (Some(_), None) => self.infect(j, Some(i)),
                        (None, Some(_)) => self.infect(i, Some(j)),
                        _ => {}
                    }
                }
            }
        }
        for one in &mut self.all {
            fly(&mut one.rescue, &mut one.car, &self.terrain, STEP);
            assert!(one.car.body.position.is_finite(), "{} blew up", one.name);
        }
        self.time += STEP;
        self.steps += 1;
    }

    /// What goes on, for the numbers.
    fn watch(&mut self, seen: &[Seen]) {
        let trace = std::env::var("TAG_TRACE")
            .ok()
            .and_then(|every| every.parse().ok());
        let (time, steps) = (self.time, self.steps);
        for one in &mut self.all {
            let p = one.car.body.position;
            one.cuts += u32::from(one.running && !one.car.drivetrain.running);
            one.running = one.car.drivetrain.running;
            let hull = one.car.setup.hull.placed(p, one.car.body.rotation);
            let mut contacts = Vec::new();
            self.terrain.obstacles.contacts(&hull, &mut contacts);
            if !contacts.is_empty() && !one.rescue.has_car() {
                one.touches += u32::from(time - one.touched > 1.0);
                one.touched = time;
            }
            let wants = !one.player.roam.arrived() && one.player.plan().is_some();
            if wants && one.car.body.velocity.length() < 0.5 {
                one.stood += STEP;
                one.longest = one.longest.max(one.stood);
            } else {
                one.stood = 0.0;
            }
            if let Some(every) = trace.filter(|&every: &u64| every > 0)
                && steps.is_multiple_of(every)
            {
                println!(
                    "{time:.1} {}{} ({:.0}, {:.0}) v {:.1} {}{:?} left {:?}, on {:?}, throttle {:.2} brake \
                     {:.2} steer {:.2} gear {} running {} wheels {:.1?}",
                    one.name,
                    if one.infected.is_some() { " INF" } else { "" },
                    p.x,
                    p.z,
                    one.car.forward_speed(),
                    if one.player.ramming { "RAM " } else { "" },
                    one.player.plan().map(|plan| match plan {
                        Plan::Flee(legs) => format!("flee {} legs", legs.len()),
                        Plan::Stand(at) => format!("stand {at:.0}"),
                        Plan::Chase { whom, by } => format!("after #{whom} by {by:.0}"),
                    }),
                    one.player.roam.time_left(),
                    one.player.roam.on(),
                    one.car.controls.throttle,
                    one.car.controls.brake,
                    one.car.controls.steer,
                    one.car.drivetrain.selected_gear(),
                    one.car.drivetrain.running,
                    one.car.corners.iter().map(|c| c.omega).collect::<Vec<_>>(),
                );
            }
        }
        for (i, one) in self.all.iter().enumerate() {
            let Some(Plan::Chase { whom, .. }) = one.player.plan() else {
                continue;
            };
            self.chasing += STEP;
            let mine = &seen[i].car;
            let behind = (self.all.iter().zip(seen)).any(|(other, theirs)| {
                let there = theirs.car.at - mine.at;
                matches!(other.player.plan(), Some(Plan::Chase { whom: w, .. }) if w == whom)
                    && theirs.id != seen[i].id
                    && there.length() < 30.0
                    && there.dot(mine.forward) > 0.8 * there.length()
                    && theirs.car.forward.dot(mine.forward) > 0.8
            });
            self.in_line += if behind { STEP } else { 0.0 };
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
            if self.all.iter().all(|one| one.infected.is_some()) {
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
            for _ in 0..8.min(seeds.len()) {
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
                        lines.lock().unwrap().push((seed, over, summary(&game)));
                    }
                });
            }
        });
        let mut lines = lines.into_inner().unwrap();
        lines.sort_by_key(|line| line.0);
        let won = lines.iter().filter(|line| line.1.is_none()).count();
        println!(
            "== {count} cars, {} rounds: the clean won {won}",
            lines.len()
        );
        for (seed, over, summary) in lines {
            println!("round {seed}: over {over:.0?} {summary}");
        }
    }
}

fn summary(game: &Game) -> String {
    let mut caught: Vec<f32> = (game.all.iter())
        .filter(|one| one.by.is_some())
        .map(|one| one.infected.unwrap() - game.spread)
        .collect();
    caught.sort_by(f32::total_cmp);
    let sum = |of: fn(&One) -> u32| game.all.iter().map(of).sum::<u32>();
    let mut thought = game.thought.clone();
    thought.sort();
    let longest = (game.all.iter())
        .max_by(|a, b| a.longest.total_cmp(&b.longest))
        .unwrap();
    format!(
        "caught at {caught:.0?}, stuck {}, rescues {}, cuts {}, touches {}, rams {}, stood {:.0} s ({}), \
         in line {:.0} of {:.0} s, thinking median {:?}, 99 % {:?}, the mind's most \
         {:?}",
        game.all
            .iter()
            .map(|one| one.player.roam.stuck)
            .sum::<u32>(),
        sum(|one| one.rescues),
        sum(|one| one.cuts),
        sum(|one| one.touches),
        sum(|one| one.rams),
        longest.longest,
        longest.name,
        game.in_line,
        game.chasing,
        thought[thought.len() / 2],
        thought[thought.len() * 99 / 100],
        game.minded.iter().max().unwrap(),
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
