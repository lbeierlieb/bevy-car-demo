//! Spins as a person meets them: drivers on keys, a pad's stick and the wheel, through the
//! game's filter (`input::filter`), on cold tires as well as warm, the automatic in D and
//! no traction control: turning in off the gas, braking in a bend, and a long run down
//! the motorway following its bends and lane changes (see "Handling").

use bevy::prelude::*;

use super::handling::slip_and_yaw;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput, STANDING_YAW};
use crate::input::filter::{self, Asked};
use crate::terrain::Terrain;

/// The trims the printers look at by default: the Shrikes and, to compare, the Merrow.
const TRIMS: &str = "shrike.3-6,shrike.4-0-r,shrike.3-7-tt,merrow.r80";

fn factory(trim: &str) -> CarSetup {
    CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim")
}

/// The trims the environment's `TRIMS` names (by commas), else `TRIMS`'.
fn trims() -> Vec<String> {
    let trims = std::env::var("TRIMS").unwrap_or(TRIMS.into());
    trims.split(',').map(String::from).collect()
}

/// The aids as the user drives: ABS, no traction control.
fn input() -> DriverInput {
    DriverInput {
        abs: true,
        traction_control: false,
        ..default()
    }
}

/// The car rolling straight on at `kmh` with the lever in D (a manual on the test's
/// automatic), its tires warm or as they leave the garage, held there 3 s on an analogue
/// pedal.
fn start(setup: CarSetup, terrain: &Terrain, kmh: f32, warm: bool) -> Car {
    let mut car = Car::spawn_at(setup, terrain, -480.0, -480.0, STANDING_YAW);
    if warm {
        car.warm_tires();
    }
    car.parking_brake = false;
    let speed = kmh / 3.6;
    car.rolling(speed);
    let engine = car.setup.engine.clone();
    if engine.automatic.is_some() {
        let omega = speed / car.setup.rear.tire.radius;
        car.drivetrain.move_lever(&engine, 1, speed, omega);
    } else {
        car.drivetrain.automatic = true;
        let gear = super::aero::gear_for(&car.setup, speed);
        car.drivetrain.shift_to(&engine, gear);
    }
    for _ in 0..(3.0 / STEP) as usize {
        let asked = Asked {
            steer: Some(crate::sim::steer_straight(&car, STANDING_YAW)),
            throttle: (0.3 + 0.5 * (speed - car.forward_speed())).clamp(0.0, 1.0),
            ..default()
        };
        one(&mut car, terrain, &asked);
    }
    car
}

/// A step of the car driven as `asked`, through the filter.
fn one(car: &mut Car, terrain: &Terrain, asked: &Asked) {
    one_with(car, terrain, asked, input());
}

fn one_with(car: &mut Car, terrain: &Terrain, asked: &Asked, input: DriverInput) {
    let input = filter::filtered(input, asked, Some(car), STEP);
    car.drive(&input, STEP);
    step_car(car, terrain, STEP);
}

/// What a run came to: the deepest body slip with the tail out of the bend (°), whether
/// it spun (past 60° either way), and the hottest tread front and rear (°C, a tire's ribs
/// averaged), and how long it took (s; `follow` only).
#[derive(Debug, Clone, Copy, Default)]
struct Outcome {
    time: f32,
    deepest: f32,
    spun: bool,
    hottest: [f32; 2],
}

impl Outcome {
    /// Takes in the car as it is, in a bend `turn`'s way (positive left).
    fn add(&mut self, car: &Car, turn: f32) {
        let (slip, _) = slip_and_yaw(car);
        let slip = slip.to_degrees();
        // Tail out of a left bend: the car moving right of where it points.
        self.deepest = self.deepest.max(-slip * turn.signum());
        self.spun |= slip.abs() > 60.0;
        for (i, corner) in car.corners.iter().enumerate() {
            let surface = &corner.tread.surface;
            let t = surface.iter().sum::<f32>() / surface.len() as f32;
            self.hottest[i / 2] = self.hottest[i / 2].max(t);
        }
    }
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mark = if self.spun { "!" } else { " " };
        write!(f, "{:5.1}{mark}", self.deepest.min(99.0))
    }
}

/// How the driver turns in.
#[derive(Clone, Copy, Debug)]
enum Hands {
    /// The left key held.
    Keys,
    /// A pad's stick pushed this far left (the default stick settings).
    Stick(f32),
    /// The wheel turned over a quarter second to where the front tires sit at their peak
    /// as the turn begins, and held.
    Wheel,
}

const HANDS: [Hands; 4] = [
    Hands::Keys,
    Hands::Stick(1.0),
    Hands::Stick(0.7),
    Hands::Wheel,
];

/// Turning in off the gas: at `kmh` the gas off (the key let go, or the pedal), 0.7 s
/// straight on, then turning left by `hands` for 2 s, still off the gas, then let go (the
/// keys and the stick) or straightened (the wheel), watched 3 s more.
fn coast_turn_in(setup: CarSetup, kmh: f32, warm: bool, hands: Hands) -> Outcome {
    const COAST: f32 = 0.7;
    const HOLD: f32 = 2.0;
    let terrain = Terrain::flat();
    let mut car = start(setup, &terrain, kmh, warm);
    let mut out = Outcome::default();
    let keys = matches!(hands, Hands::Keys);
    let mut wheel = None;
    let mut t = 0.0;
    while t < COAST + HOLD + 3.0 {
        let turning = (COAST..COAST + HOLD).contains(&t);
        let mut asked = Asked {
            throttle_keys: keys,
            brake_keys: keys,
            ..default()
        };
        match hands {
            Hands::Keys => asked.steer_keys = if turning { 1.0 } else { 0.0 },
            Hands::Stick(push) => {
                asked.steer = Some(if turning { push } else { 0.0 });
                asked.stick = Some(filter::StickSteering::default());
            }
            Hands::Wheel if t < COAST => {
                asked.steer = Some(crate::sim::steer_straight(&car, STANDING_YAW));
            }
            Hands::Wheel => {
                let target = *wheel
                    .get_or_insert_with(|| filter::stick_target(&car.setup, &car.body, 1.0, 1.0));
                let ramp = ((t - COAST) / 0.25).min(1.0);
                let back = ((t - COAST - HOLD) / 0.4).clamp(0.0, 1.0);
                asked.steer = Some(target * ramp * (1.0 - back));
            }
        }
        one(&mut car, &terrain, &asked);
        if t >= COAST {
            out.add(&car, 1.0);
        }
        t += STEP;
    }
    out
}

/// Every coasting turn-in of `setup` (warm and cold, at 90 and 120 km/h, by every hand):
/// the outcomes, and the slides' depths summed (a spin counting 90°).
fn coast_turn_ins_of(setup: &CarSetup) -> (Vec<Outcome>, f32) {
    let mut outcomes = Vec::new();
    for warm in [true, false] {
        for kmh in [90.0, 120.0] {
            for hands in HANDS {
                outcomes.push(coast_turn_in(setup.clone(), kmh, warm, hands));
            }
        }
    }
    let depth = |o: &Outcome| if o.spun { 90.0 } else { o.deepest.min(90.0) };
    let sum = outcomes.iter().map(depth).sum();
    (outcomes, sum)
}

/// Runs `line` for every trim of `trims()` on threads of their own and prints the lines.
fn print_trims(title: &str, line: fn(&str) -> String) {
    let lines: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (trims().into_iter())
            .map(|trim| scope.spawn(move || format!("{trim:16}{}", line(&trim))))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!("{title}");
    for line in lines {
        println!("{line}");
    }
}

/// Prints the coasting turn-ins (`TRIMS=…`):
/// `cargo test --profile release-dev coast_turn_ins -- --ignored --nocapture`
#[test]
#[ignore]
fn coast_turn_ins() {
    print_trims(
        "the slides summed | warm 90, warm 120, cold 90, cold 120 km/h: keys, stick, stick 0.7, \
         wheel (°, ! spun)",
        |trim| {
            let (outcomes, sum) = coast_turn_ins_of(&factory(trim));
            let mut line = format!(" {sum:4.0}");
            for (i, o) in outcomes.iter().enumerate() {
                if i % HANDS.len() == 0 {
                    line += " |";
                }
                line += &format!("{o}");
            }
            line
        },
    );
}

/// The driver steady round a left-hand bend at `kmh` and `asked` g on an analogue pedal,
/// then holding the wheel still and going to `throttle` and `brake` for two seconds: the
/// most the tail swings out beyond where it was (°), and whether it spun.
fn pedal_step(
    setup: CarSetup,
    kmh: f32,
    asked: f32,
    warm: bool,
    throttle: f32,
    brake: f32,
) -> Outcome {
    let terrain = Terrain::flat();
    let speed = kmh / 3.6;
    let radius = speed * speed / (asked * 9.81);
    let mut car = start(setup, &terrain, kmh, warm);
    for _ in 0..(3.0 / STEP) as usize {
        let forward = car.forward_speed();
        let (_, yaw) = slip_and_yaw(&car);
        let wanted = forward.max(1.0) / radius;
        let asked = Asked {
            steer: Some((car.controls.steer + 4.0 * (wanted - yaw) * STEP).clamp(-1.0, 1.0)),
            throttle: (0.4 + 0.6 * (speed - forward)).clamp(0.0, 1.0),
            ..default()
        };
        one(&mut car, &terrain, &asked);
    }
    let before = slip_and_yaw(&car).0.to_degrees();
    let steer = car.controls.steer;
    let mut out = Outcome {
        deepest: -before,
        ..default()
    };
    for _ in 0..(2.0 / STEP) as usize {
        let asked = Asked {
            steer: Some(steer),
            throttle,
            brake,
            ..default()
        };
        one(&mut car, &terrain, &asked);
        out.add(&car, 1.0);
    }
    out.deepest += before;
    out
}

/// Braking lightly in a bend at 0.9 of the grip, the wheel held: at 100 and 150 km/h,
/// warm and cold.
fn braking_in_bends(setup: &CarSetup) -> Vec<Outcome> {
    let mut outcomes = Vec::new();
    for kmh in [100.0, 150.0] {
        let limit = super::aero::grip_at(setup, kmh);
        for warm in [true, false] {
            outcomes.push(pedal_step(setup.clone(), kmh, 0.9 * limit, warm, 0.0, 0.2));
        }
    }
    outcomes
}

/// Prints the tail lifting off and braking in a steady bend (`TRIMS=…`):
/// `cargo test --profile release-dev pedal_steps -- --ignored --nocapture`
#[test]
#[ignore]
fn pedal_steps() {
    print_trims(
        "the tail out (°) at 0.9 of the grip per speed: warm lifting off, braking 0.2, 0.4; \
         cold the same",
        |trim| {
            let setup = factory(trim);
            let mut line = String::new();
            for kmh in [60.0, 100.0, 150.0] {
                let limit = super::aero::grip_at(&setup, kmh);
                line += &format!(" | {kmh:.0}:");
                for warm in [true, false] {
                    for brake in [0.0, 0.2, 0.4] {
                        let o = pedal_step(setup.clone(), kmh, 0.9 * limit, warm, 0.0, brake);
                        line += &format!("{o}");
                    }
                }
            }
            line
        },
    );
}

/// What the pedals do over a stretch of road.
#[derive(Clone, Copy, Debug)]
enum Pedal {
    /// Holding a speed (km/h): on keys the gas pressed under it, let go over it.
    Hold(f32),
    /// Off both.
    Coast,
    /// The brake pressed this far (keys: held).
    Brake(f32),
    /// The brake pressed this far down to a speed (km/h), then off both.
    BrakeTo(f32, f32),
    /// The throttle this far (keys: held from half way).
    Gas(f32),
}

/// A stretch of road: its length (m), its curvature (1/m, positive left), the pedals.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    length: f32,
    curvature: f32,
    pedal: Pedal,
}

const fn stretch(length: f32, curvature: f32, pedal: Pedal) -> Stretch {
    Stretch {
        length,
        curvature,
        pedal,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Driver {
    Keys,
    Stick,
    Wheel,
    /// On keys with traction control and ABS, and those in the driving mode Safe.
    Aided,
    Safe,
    /// On keys and on a stick in the driving mode Drift.
    DriftKeys,
    DriftStick,
}

const DRIVERS: [Driver; 3] = [Driver::Keys, Driver::Stick, Driver::Wheel];

/// A person's unsteadiness, the same for a seed.
struct Noise(u64);

impl Noise {
    /// From -1 to 1.
    fn next(&mut self) -> f32 {
        self.0 = (self.0)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

/// `setup` driven along `road` from `kmh` by `driver`, who sees the car `REACTION` late
/// and steers for the yaw rate the road's bend and heading want: the wheel's angle for
/// it, made up for what the car doesn't give; on keys tapped towards that; a stick pushed
/// for it as a share of the front tires' peak. A little unsteady (`seed`). On keys the gas
/// is limited by the gear as the default profile has it.
fn follow(
    setup: CarSetup,
    kmh: f32,
    warm: bool,
    driver: Driver,
    road: &[Stretch],
    seed: u64,
) -> Outcome {
    const REACTION: f32 = 0.15;
    let terrain = Terrain::flat();
    let mut car = start(setup, &terrain, kmh, warm);
    let first = crate::car::heading(car.body.rotation);
    let wheelbase = car.setup.rear_z - car.setup.front_z;
    let lock = car.setup.max_steer;
    let peak = car.setup.front.tire.peak_angle();
    let stick = matches!(driver, Driver::Stick | Driver::DriftStick);
    let keys = !stick && driver != Driver::Wheel;
    let drifts = matches!(driver, Driver::DriftKeys | Driver::DriftStick);
    let mut drifting = filter::Drifting::default();
    let aided = matches!(driver, Driver::Aided | Driver::Safe);
    let total: f32 = road.iter().map(|s| s.length).sum();
    let delay = (REACTION / STEP).round() as usize;
    let mut seen = std::collections::VecDeque::new();
    let (mut travelled, mut last) = (0.0, car.body.position);
    let mut out = Outcome::default();
    let mut noise = Noise(seed);
    let (mut wobble, mut wheel, mut push, mut gas_on) = (0.0, 0.0f32, 0.0f32, false);
    while travelled < total {
        // Where on the road: its stretch, and the heading the road has here.
        let (mut at, mut heading, mut here) = (0.0, first, road[0]);
        for s in road {
            heading += s.curvature * (travelled - at).clamp(0.0, s.length);
            here = *s;
            at += s.length;
            if travelled < at {
                break;
            }
        }
        let (_, yaw) = slip_and_yaw(&car);
        let off = {
            use std::f32::consts::{PI, TAU};
            (heading - crate::car::heading(car.body.rotation) + PI).rem_euclid(TAU) - PI
        };
        let speed = car.forward_speed().max(1.0);
        seen.push_back((off, yaw, speed, here.curvature, car.controls.steer));
        let (off, yaw, speed, curvature, steered) = if seen.len() > delay {
            seen.pop_front().unwrap()
        } else {
            *seen.front().unwrap()
        };
        wobble += (0.6 * noise.next() - wobble) * 0.02;
        // The yaw rate wanted (rad/s), and how far short of it the car is.
        let wanted = speed * curvature + 0.8 * off;
        let short = wanted - yaw + 0.05 * wobble;
        let mut asked = Asked {
            throttle_keys: keys,
            brake_keys: keys,
            safe: driver == Driver::Safe,
            ..default()
        };
        if stick {
            let per = wheelbase / speed / peak;
            push = (push + 3.0 * short * per * STEP).clamp(-1.0, 1.0);
            asked.steer = Some((wanted * per + push + 0.1 * short * per).clamp(-1.0, 1.0));
            asked.stick = Some(filter::StickSteering::default());
        } else {
            let per = wheelbase / speed / lock;
            wheel += 3.0 * short * per * STEP;
            let steering = wanted * per + wheel + 0.1 * short * per;
            if keys {
                asked.steer_keys = if steering > steered + 0.01 {
                    1.0
                } else if steering < steered - 0.01 {
                    -1.0
                } else {
                    0.0
                };
            } else {
                asked.steer = Some(steering.clamp(-1.0, 1.0));
            }
        }
        let now = car.forward_speed() * 3.6;
        match here.pedal {
            Pedal::Hold(target) if keys => {
                gas_on = now < target - 3.0 || (gas_on && now <= target);
                asked.throttle = if gas_on { 1.0 } else { 0.0 };
            }
            Pedal::Hold(target) => asked.throttle = (0.3 + 0.1 * (target - now)).clamp(0.0, 1.0),
            Pedal::Coast => {}
            Pedal::Brake(x) => asked.brake = if keys { 1.0 } else { x },
            Pedal::BrakeTo(target, x) if now > target => {
                asked.brake = if keys { 1.0 } else { x };
            }
            Pedal::BrakeTo(..) => {}
            Pedal::Gas(x) if keys => asked.throttle = if x >= 0.5 { 1.0 } else { 0.0 },
            Pedal::Gas(x) => asked.throttle = x,
        }
        if keys && driver != Driver::Safe && !drifts {
            let limits = crate::input::DEFAULT_THROTTLE_BY_GEAR;
            asked.throttle *= crate::input::throttle_limit(&limits, car.drivetrain.gear);
        }
        if drifts {
            drifting = drifting.next(&asked, &car, STEP);
            asked.drift = Some(drifting);
        }
        let switches = DriverInput {
            traction_control: aided,
            abs: aided || drifts || input().abs,
            ..input()
        };
        one_with(&mut car, &terrain, &asked, switches);
        out.time += STEP;
        out.add(&car, if curvature != 0.0 { curvature } else { yaw });
        travelled += car.body.position.distance(last);
        last = car.body.position;
        if out.spun || car.forward_speed() < 3.0 {
            break;
        }
    }
    out
}

/// The motorway at `kmh`: fast bends either way (900 to 600 m), lane changes, lifting off
/// in a bend and braking in one, some 6 km.
fn motorway(kmh: f32) -> Vec<Stretch> {
    let hold = Pedal::Hold(kmh);
    // A lane (3.5 m) across over 120 m: arcs of opposite curvature.
    let lane = |left: f32| {
        let k = left * 4.0 * 3.5 / (60.0f32 * 60.0);
        [
            stretch(30.0, k, hold),
            stretch(60.0, -k, hold),
            stretch(30.0, k, hold),
        ]
    };
    let mut road = vec![stretch(300.0, 0.0, hold)];
    for (i, radius) in [900.0, 700.0, 600.0].into_iter().enumerate() {
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        road.extend(lane(side));
        road.push(stretch(200.0, 0.0, hold));
        road.push(stretch(400.0, side / radius, hold));
        road.push(stretch(150.0, side / radius, Pedal::Coast));
        road.push(stretch(200.0, side / radius, hold));
        road.extend(lane(-side));
        road.push(stretch(300.0, -side / radius, hold));
        road.push(stretch(80.0, -side / radius, Pedal::Brake(0.5)));
        road.push(stretch(300.0, -side / radius, hold));
        road.push(stretch(200.0, 0.0, hold));
    }
    road
}

/// A time trial's slower bends of `radius` (m), three right angles either way from `kmh`:
/// braking in to about the grip, trail-braking, a little gas, lifting mid-bend, the gas on
/// the way out and down the straight.
fn bends(kmh: f32, radius: f32) -> Vec<Stretch> {
    let entry = (1.12f32 * 9.81 * radius).sqrt() * 3.6;
    let arc = std::f32::consts::FRAC_PI_2 * radius;
    let mut road = vec![stretch(150.0, 0.0, Pedal::Hold(kmh))];
    for side in [1.0, -1.0, 1.0] {
        let k = side / radius;
        road.push(stretch(120.0, 0.0, Pedal::BrakeTo(entry + 15.0, 0.9)));
        road.push(stretch(25.0, 0.7 * k, Pedal::BrakeTo(entry, 0.6)));
        road.push(stretch(0.3 * arc, k, Pedal::Gas(0.15)));
        road.push(stretch(0.2 * arc, k, Pedal::Coast));
        road.push(stretch(0.5 * arc, k, Pedal::Gas(0.4)));
        road.push(stretch(40.0, 0.0, Pedal::Gas(0.6)));
        road.push(stretch(110.0, 0.0, Pedal::Gas(1.0)));
    }
    road
}

/// Prints the roads driven every way (`TRIMS=…`): the motorway at 210, 230 and 250 km/h
/// and the bends from 90 (40 m), 120 (60 m) and 150 km/h (100 m), each warm and cold with
/// three drivers' unsteadiness; per driver the spins, the deepest slide of the rest and
/// the hottest treads front and rear.
/// `cargo test --profile release-dev roads -- --ignored --nocapture`
#[test]
#[ignore]
fn roads() {
    print_trims(
        "per road, per driver (keys, stick, wheel): spun of the runs, the deepest slide of \
         the rest, the hottest treads front/rear",
        |trim| {
            let setup = factory(trim);
            let roads = [
                ("motorway", [210.0, 230.0, 250.0].map(|k| (k, motorway(k)))),
                (
                    "bends",
                    [(90.0, 40.0), (120.0, 60.0), (150.0, 100.0)].map(|(k, r)| (k, bends(k, r))),
                ),
            ];
            let mut line = String::new();
            for (name, runs) in &roads {
                line += &format!(" | {name}:");
                for driver in DRIVERS {
                    let (mut spun, mut count, mut deepest) = (0, 0, 0.0f32);
                    let mut hot = [0.0f32; 2];
                    for (kmh, road) in runs {
                        for warm in [true, false] {
                            for seed in 1..=3 {
                                let o = follow(setup.clone(), *kmh, warm, driver, road, seed);
                                count += 1;
                                hot = [0, 1].map(|i| hot[i].max(o.hottest[i]));
                                if o.spun {
                                    spun += 1;
                                } else {
                                    deepest = deepest.max(o.deepest);
                                }
                            }
                        }
                    }
                    line += &format!(
                        " {spun:2}/{count} {deepest:4.1}° {:3.0}/{:3.0}°C",
                        hot[0], hot[1]
                    );
                }
            }
            line
        },
    );
}

/// Prints a stretch of slower bends on keys (`TRIMS=…`), with the aids and in Safe: braking
/// in to `entry` of the grip's speed and flat out from there. The time (s) and the deepest
/// slide, `!` spun, for bends of 40, 60 and 100 m.
/// `cargo test --profile release-dev safe_on_the_road -- --ignored --nocapture`
#[test]
#[ignore]
fn safe_on_the_road() {
    print_trims(
        "bends of 40, 60, 100 m entered at 0.85, 1.0, 1.15 of the grip's speed: the aids | Safe",
        |trim| {
            let setup = factory(trim);
            let mut line = String::new();
            for (kmh, radius) in [(90.0, 40.0), (120.0, 60.0), (150.0, 100.0)] {
                for entry in [0.85, 1.0, 1.15] {
                    let road: Vec<Stretch> = (bends(kmh, radius).into_iter())
                        .map(|s| {
                            let pedal = match s.pedal {
                                Pedal::BrakeTo(to, x) => Pedal::BrakeTo(to * entry, x),
                                Pedal::Hold(kmh) => Pedal::Hold(kmh),
                                _ => Pedal::Gas(1.0),
                            };
                            Stretch { pedal, ..s }
                        })
                        .collect();
                    let run = |driver| {
                        let o = follow(setup.clone(), kmh, true, driver, &road, 1);
                        format!("{:5.1}{o}", o.time)
                    };
                    line += &format!(" {}|{}", run(Driver::Aided), run(Driver::Safe));
                }
                line += "\n                ";
            }
            line
        },
    );
}

/// Prints a country road's bends of 60 and 100 m and the motorway at 130 km/h, driven normally
/// in Drift on a stick and on keys, and in Safe (`TRIMS=…`): the time (s) and the deepest slide,
/// `!` spun; a short time is a run a drift slowed until it coasted to a halt before a bend.
/// `cargo test --profile release-dev drift_on_the_road -- --ignored --nocapture`
#[test]
#[ignore]
fn drift_on_the_road() {
    print_trims("stick, keys: bends of 60, 100 m; the motorway", |trim| {
        let setup = factory(trim);
        let roads = [
            (80.0, country(80.0, 60.0)),
            (100.0, country(100.0, 100.0)),
            (130.0, motorway(130.0)),
        ];
        let mut line = String::new();
        for (kmh, road) in &roads {
            for driver in [Driver::DriftStick, Driver::DriftKeys, Driver::Safe] {
                let o = follow(setup.clone(), *kmh, true, driver, road, 1);
                line += &format!(" {:5.1}{o}", o.time);
            }
            line += " |";
        }
        line
    });
}

/// `bends` as one drives them on a country road: well within the grip, with a little gas
/// through them and all of it down the straights.
fn country(kmh: f32, radius: f32) -> Vec<Stretch> {
    let entry = (0.6f32 * 9.81 * radius).sqrt() * 3.6;
    let arc = std::f32::consts::FRAC_PI_2 * radius;
    let mut road = vec![stretch(150.0, 0.0, Pedal::Hold(kmh))];
    for side in [1.0, -1.0, 1.0, -1.0] {
        let k = side / radius;
        road.push(stretch(100.0, 0.0, Pedal::BrakeTo(entry, 0.5)));
        road.push(stretch(arc, k, Pedal::Hold(entry)));
        road.push(stretch(100.0, 0.0, Pedal::Gas(1.0)));
    }
    road
}

/// The wide Shrikes (the 4.0 R and the 3.7 TT, factory, no traction control, the
/// automatic in D) forgive a person at least as the 3.6 does: turning in off the gas on
/// keys, a stick or the wheel, warm or cold, they never spin and slide less all told than
/// the 3.6; braking lightly in a bend near the grip with the wheel held, the tail comes
/// out only a little; and down the motorway at 210 and 230 km/h (bends, lane changes,
/// lifting off and braking in a bend), no driver spins them. The steady balance
/// (`balance_by_speed`) and the bot lifting off
/// (`the_shrike_understeers_and_its_tail_comes_round_lifting_off`) miss all three.
/// `coast_turn_ins`, `pedal_steps` and `roads` print the numbers.
///
/// Except the 3.7 TT's cold-tyre turn-ins on the full stick, which it spins at some speeds
/// (as the 3.6 does at all): its slides there count in the sum but may spin (see the
/// backlog).
#[test]
fn the_wide_shrikes_forgive_a_person_as_the_3_6_does() {
    let narrow = coast_turn_ins_of(&factory("shrike.3-6")).1;
    let lines: Vec<String> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for trim in ["shrike.4-0-r", "shrike.3-7-tt"] {
            handles.push(scope.spawn(move || {
                let setup = factory(trim);
                let (outcomes, sum) = coast_turn_ins_of(&setup);
                // `coast_turn_ins_of`'s order: warm, then cold; 90, then 120 km/h; `HANDS`.
                let excused = |i: usize| {
                    let (cold, hands) = (i >= 2 * HANDS.len(), HANDS[i % HANDS.len()]);
                    trim == "shrike.3-7-tt"
                        && cold
                        && matches!(hands, Hands::Stick(push) if push >= 1.0)
                };
                assert!(
                    (outcomes.iter().enumerate()).all(|(i, o)| !o.spun || excused(i))
                        && sum < narrow,
                    "{trim} turning in off the gas: {sum:.0}° all told (the 3.6 {narrow:.0}°), \
                     {outcomes:?}"
                );
                let braking = braking_in_bends(&setup);
                assert!(
                    braking.iter().all(|o| !o.spun && o.deepest < 15.0),
                    "{trim} braking in a bend: {braking:?}"
                );
                let braking: Vec<String> = braking.iter().map(|o| format!("{o}")).collect();
                format!(
                    "{trim}: turning in off the gas {sum:.0}° all told (the 3.6 {narrow:.0}°), \
                     braking in a bend {}",
                    braking.join("")
                )
            }));
            for driver in DRIVERS {
                handles.push(scope.spawn(move || {
                    let setup = factory(trim);
                    let mut deepest = 0.0f32;
                    for kmh in [210.0, 230.0] {
                        for warm in [true, false] {
                            let o = follow(setup.clone(), kmh, warm, driver, &motorway(kmh), 1);
                            assert!(
                                !o.spun,
                                "{trim} spun on the motorway: {driver:?}, {kmh} km/h, warm {warm}"
                            );
                            deepest = deepest.max(o.deepest);
                        }
                    }
                    format!("{trim} on the motorway, {driver:?}: {deepest:.1}°")
                }));
            }
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for line in lines {
        println!("{line}");
    }
}
