//! Taking a gear out and putting first in, driven through `Car::drive` with the input the
//! game sends (an H-shifter's gates, shift presses, a clutch pedal or none): the engine
//! runs on when the lever leaves a gate with the clutch up, however low it was dragged,
//! and idles on steadily while first goes in at a standstill with the automatic clutch.

use bevy::prelude::*;

use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::terrain::Terrain;

/// The car standing on flat ground, warm tires, the parking brake off, as built (a manual
/// in first).
fn standing(trim: &str) -> (Car, Terrain) {
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("the trim");
    let terrain = Terrain::flat();
    (Car::standing(setup, &terrain), terrain)
}

/// A step driven by `input`, as the game and the server do it.
fn step(car: &mut Car, terrain: &Terrain, input: DriverInput) {
    car.drive(&input, STEP);
    step_car(car, terrain, STEP);
}

/// How the driver takes the gear out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Out {
    /// An H-shifter's lever pulled out of its gate.
    Lever,
    /// A shift down from first (keys, paddles, the shifter's sequential buttons).
    Press,
}

/// What the engine did when a gear came out.
#[derive(Debug)]
struct Taken {
    /// Its speed as the gear came out (rpm), and whether it still ran then.
    before: f32,
    ran: bool,
    /// Over the 2.5 s after: the lowest speed, the speed at the end, still running.
    lowest: f32,
    end: f32,
    running: bool,
    /// The gear a step after the lever left the gate.
    gear: i8,
}

/// Rolls in `gear` with the clutch up at the speed that turns the engine at `rpm`, drives
/// 0.2 s on `throttle` and `brake`, then takes the gear out without touching the clutch
/// (`pedal`: a clutch pedal is bound, and not pressed) and keeps the pedals for 2.5 s.
fn out_of_gear(
    trim: &str,
    pedal: bool,
    how: Out,
    gear: i8,
    rpm: f32,
    throttle: f32,
    brake: f32,
) -> Taken {
    let (mut car, terrain) = standing(trim);
    let engine = car.setup.engine.clone();
    let speed = rpm / engine.rpm_in(gear, 1.0) * car.setup.axle(true).tire.radius;
    let lever = |gate: i8| (how == Out::Lever).then_some(gate);
    let free = DriverInput {
        clutch: pedal.then_some(0.0),
        shifter: lever(0),
        traction_control: true,
        abs: true,
        ..default()
    };
    let pressed = DriverInput {
        clutch: pedal.then_some(1.0),
        ..free
    };
    let in_gear = DriverInput {
        shifter: lever(gear),
        ..free
    };
    // (Up and down it moves as the road has it: along its raised nose it would take off,
    // and crash as it lands.)
    let roll = |car: &mut Car| {
        let vertical = car.body.velocity.y;
        car.rolling(speed);
        car.body.velocity.y = vertical;
    };
    // Into the gear: with the lever through neutral, by presses from the first it's built in.
    step(&mut car, &terrain, pressed);
    for i in 0..90 {
        roll(&mut car);
        let shift = (how == Out::Press && i == 0) as i8 * (gear - 1);
        step(
            &mut car,
            &terrain,
            DriverInput {
                shifter: lever(gear),
                ..pressed
            }
            .shifting(shift),
        );
    }
    // The clutch comes up, the wheels bring the engine to their speed.
    for _ in 0..120 {
        roll(&mut car);
        step(&mut car, &terrain, in_gear);
    }
    assert_eq!(car.drivetrain.gear, gear, "{trim} into {gear}");
    for _ in 0..24 {
        step(
            &mut car,
            &terrain,
            DriverInput {
                throttle,
                brake,
                ..in_gear
            },
        );
    }
    let (before, ran) = (car.drivetrain.rpm, car.drivetrain.running);
    let out = DriverInput {
        throttle,
        brake,
        ..free
    };
    let shift = if how == Out::Press { -gear } else { 0 };
    step(&mut car, &terrain, out.shifting(shift));
    let gear = car.drivetrain.gear;
    let mut lowest = car.drivetrain.rpm;
    for _ in 0..300 {
        step(&mut car, &terrain, out);
        lowest = lowest.min(car.drivetrain.rpm);
    }
    assert_eq!(car.drivetrain.gear, 0);
    Taken {
        before,
        ran,
        lowest,
        end: car.drivetrain.rpm,
        running: car.drivetrain.running,
        gear,
    }
}

/// Out of every gear without the clutch, rolling from under idle to 3000 rpm, coasting,
/// on the gas and braking: an engine that ran in gear runs on in neutral.
fn runs_on_out_of_gear(trim: &str) {
    let idle = (standing(trim).0.setup.engine).idle_rpm();
    let pedals = [(0.0, 0.0), (0.3, 0.0), (0.0, 0.6)];
    let mut cases = Vec::new();
    for pedal in [true, false] {
        for rpm in [650.0, 800.0, 1000.0, 1500.0, 3000.0] {
            cases.extend(pedals.map(|(gas, brake)| (pedal, Out::Lever, 2, rpm, gas, brake)));
        }
        for gear in [1, 3] {
            for rpm in [800.0, 1000.0] {
                cases.push((pedal, Out::Lever, gear, rpm, 0.0, 0.0));
                cases.push((pedal, Out::Lever, gear, rpm, 0.0, 0.6));
            }
        }
        for rpm in [800.0, 1000.0, 1500.0] {
            cases.push((pedal, Out::Press, 1, rpm, 0.0, 0.0));
            cases.push((pedal, Out::Press, 1, rpm, 0.0, 0.6));
        }
    }
    for (pedal, how, gear, rpm, gas, brake) in cases {
        let taken = out_of_gear(trim, pedal, how, gear, rpm, gas, brake);
        let case = format!(
            "{trim} pedal {pedal} {how:?} gear {gear} at {rpm} rpm gas {gas} brake {brake}: {taken:?}"
        );
        println!("{case}");
        // Braked under the stall speed in gear with the clutch up, it has stalled before.
        if !taken.ran {
            continue;
        }
        assert!(taken.running, "stalled: {case}");
        if pedal && how == Out::Lever {
            assert_eq!(taken.gear, 0, "the gear stays in: {case}");
        }
        if gas == 0.0 {
            // Back at idle, and never far under where it was or under what idle control
            // lets a free engine fall to coming down (up to 330 rpm under idle, the V8).
            assert!((taken.end - idle).abs() < 150.0, "not idling: {case}");
            assert!(
                taken.lowest > taken.before.min(idle * 0.6) - 30.0,
                "dips: {case}"
            );
        } else {
            // In neutral on the gas it revs up; at once when the driver's hand took the
            // gear out (the automatic clutch's shift shuts the throttle while it lasts).
            assert!(taken.end > 3000.0, "{case}");
            if pedal && how == Out::Lever {
                assert!(taken.lowest > taken.before - 30.0, "the gas waits: {case}");
            }
        }
    }
}

#[test]
fn the_start_car_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("vireo.1-6");
}

#[test]
fn a_two_litre_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("tessel.2-0r");
}

#[test]
fn a_turbo_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("harlow.2-3t");
}

#[test]
fn a_v8_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("corwin.4-7");
}

/// Standing, idling in neutral with no clutch pedal, first goes in by a shift press and
/// by an H-shifter's gate: the automatic clutch stays open, so the engine idles on as in
/// neutral (within 3 rpm in these four) and the car stands.
#[test]
fn first_goes_in_at_idle_without_pulling_the_revs_down() {
    for trim in ["vireo.1-6", "corwin.4-7", "harlow.2-3t", "merrow.r80"] {
        for gate in [false, true] {
            let (mut car, terrain) = standing(trim);
            let idle = car.setup.engine.idle_rpm();
            let neutral = DriverInput {
                shifter: gate.then_some(0),
                traction_control: true,
                abs: true,
                ..default()
            };
            let press = |shift: i8| if gate { 0 } else { shift };
            step(&mut car, &terrain, neutral.shifting(press(-1)));
            let mut band = (f32::MAX, 0.0f32);
            for i in 0..600 {
                step(&mut car, &terrain, neutral);
                if i >= 300 {
                    band = (
                        band.0.min(car.drivetrain.rpm),
                        band.1.max(car.drivetrain.rpm),
                    );
                }
            }
            assert_eq!(car.drivetrain.gear, 0);
            let first = DriverInput {
                shifter: gate.then_some(1),
                ..neutral
            };
            step(&mut car, &terrain, first.shifting(press(1)));
            let mut lowest = f32::MAX;
            for _ in 0..360 {
                step(&mut car, &terrain, first);
                lowest = lowest.min(car.drivetrain.rpm);
            }
            let (rpm, speed) = (car.drivetrain.rpm, car.forward_speed());
            let case = format!(
                "{trim} gate {gate}: idle {idle}, in neutral {band:?}, lowest {lowest} into first, then {rpm}, {speed} m/s"
            );
            println!("{case}");
            assert!(car.drivetrain.running && car.drivetrain.gear == 1, "{case}");
            assert!(band.0 > idle - 20.0 && band.1 < idle + 20.0, "{case}");
            assert!(
                lowest > band.0 - 10.0 && (rpm - idle).abs() < 10.0,
                "{case}"
            );
            assert!(speed.abs() < 0.05, "{case}");
        }
    }
}

/// The dog box (`Gearbox::dogs`) fitted at a shop in place of `trim`'s gearbox.
fn with_dogs(trim: &str) -> CarSetup {
    let catalogue = crate::catalogue::builtin();
    let kind = crate::items::Kind::Gearbox;
    let spec = crate::fitting::with_part(&catalogue, trim, kind, "gearbox.k-6-speed-dog-transaxle");
    spec.setup()
}

/// The ignition cut as other cars hear it.
fn heard_cut(car: &Car) -> bool {
    crate::audio::EngineRun::of(&car.drivetrain).cut
}

/// Renders the formula car on the dog box flat out through the gears from standing (its
/// ignition cut cracking at each shift) to `<DOG_BOX_WAV>/dog-box.wav` (default
/// `dog-box-wav`), as heard from the chase camera.
#[test]
#[ignore]
fn write_dog_box_wav() {
    let dir = std::env::var("DOG_BOX_WAV").unwrap_or("dog-box-wav".into());
    std::fs::create_dir_all(&dir).unwrap();
    let setup = with_dogs("skerry.2-0");
    let character = crate::looks::Looks::of(&setup).engine;
    let mut runs = Vec::new();
    let mut step = 0;
    flat_out_through_the_gears(setup, false, 9.0, &mut |car| {
        // (The game's frames: 60 a second.)
        if step % 2 == 0 {
            runs.push(crate::audio::EngineRun::of(&car.drivetrain));
        }
        step += 1;
    });
    let path = std::path::Path::new(&dir).join("dog-box.wav");
    crate::audio::write_heard(&path, &character, &runs);
    println!("{}", path.display());
}

/// What a run flat out through the gears did.
#[derive(Debug)]
struct Flat {
    /// Seconds from 100 to 200 km/h, and km/h at the end.
    hundred_to_two: f32,
    speed: f32,
    /// The least throttle plate the engine ran with from second gear on, and the top gear
    /// reached.
    least_plate: f32,
    gear: i8,
    /// The most any gear and the clutch wore, the engine's worst part, and the most it
    /// knocked (degrees past the limit).
    gears: f32,
    clutch: f32,
    engine: f32,
    knock: f32,
}

/// Flat out from standing for `seconds`, up a gear by a press near the redline without
/// lifting or touching the clutch (from 1.5 s on); with a clutch `pedal` bound, it's let
/// up over the first second to pull away and stays up after. `watch` sees the car after
/// every step.
fn flat_out_through_the_gears(
    setup: CarSetup,
    pedal: bool,
    seconds: f32,
    watch: &mut dyn FnMut(&Car),
) -> Flat {
    let terrain = Terrain::flat();
    let mut car = Car::standing(setup, &terrain);
    let engine = car.setup.engine.clone();
    let shift_at = engine.redline_rpm() - 300.0;
    let (mut time, mut since) = (0.0f32, 0.0f32);
    let mut marks = [f32::INFINITY; 2];
    let (mut least_plate, mut knock) = (1.0f32, 0.0f32);
    let gear_wear = |car: &Car| car.drivetrain.gear_wear.iter().copied().fold(0.0, f32::max);
    let worn = gear_wear(&car);
    while time < seconds {
        let mut input = DriverInput {
            steer: crate::sim::steer_straight(&car, crate::car::STANDING_YAW),
            throttle: 1.0,
            clutch: pedal.then_some(((1.0 - time) / 0.8).clamp(0.0, 1.0)),
            traction_control: true,
            abs: true,
            ..DriverInput::for_car(&car)
        };
        let gear = car.drivetrain.gear;
        // (Not before the clutch is up after pulling away.)
        let up = time > 1.5 && since > 0.5 && car.drivetrain.rpm > shift_at;
        if up && gear >= 1 && gear < engine.top_gear() {
            input = input.shifting(1);
            since = 0.0;
        }
        car.drive(&input, STEP);
        step_car(&mut car, &terrain, STEP);
        watch(&car);
        time += STEP;
        since += STEP;
        knock = knock.max(car.drivetrain.engine.knock);
        if car.drivetrain.gear >= 2 {
            least_plate = least_plate.min(car.drivetrain.engine.throttle);
        }
        let speed = car.forward_speed() * 3.6;
        for (mark, at) in marks.iter_mut().zip([100.0, 200.0]) {
            if speed >= at && !mark.is_finite() {
                *mark = time;
            }
        }
    }
    Flat {
        hundred_to_two: marks[1] - marks[0],
        speed: car.forward_speed() * 3.6,
        least_plate,
        gear: car.drivetrain.gear,
        gears: gear_wear(&car) - worn,
        clutch: car.drivetrain.clutch_wear,
        engine: car.drivetrain.engine.damage.worst(8),
        knock,
    }
}

/// The dog box goes into the formula car's 2.0 at a shop in place of its synchro
/// close-ratio box and drives: flat out through the gears (with the automatic clutch, and with
/// a clutch pedal bound but up after pulling away) every shift goes in, the throttle never
/// closes (traction control eases it a little in second), it's quicker from 100 to 200
/// km/h (by most against the automatic clutch's wait for the revs; a driver's clutch
/// coming straight back up doesn't wait), and the gears wear a fraction of what the
/// synchros do, the clutch next to nothing besides pulling away.
#[test]
fn the_dog_box_shifts_flat_out_in_the_formula_car() {
    let trim = "skerry.2-0";
    let dogs = with_dogs(trim);
    assert!(dogs.engine.dogs && dogs.engine.gears.len() == 6);
    let stock = CarSetup::of_trim(&crate::catalogue::builtin(), trim).unwrap();
    assert!(!stock.engine.dogs);
    for pedal in [false, true] {
        // Heard: the ignition cut only on the dog box (`audio`'s crack).
        let (mut synchro_cut, mut dog_cut) = (0u32, 0u32);
        let synchro = flat_out_through_the_gears(stock.clone(), pedal, 14.0, &mut |car| {
            synchro_cut += u32::from(heard_cut(car));
        });
        let dog = flat_out_through_the_gears(dogs.clone(), pedal, 14.0, &mut |car| {
            dog_cut += u32::from(heard_cut(car));
        });
        assert_eq!(synchro_cut, 0);
        // Some time cut each shift.
        let cut = dog_cut as f32 * STEP;
        assert!(cut > 0.05 * f32::from(dog.gear - 1), "{cut} s");
        println!("pedal {pedal}: synchro {synchro:?}\n            dog {dog:?}");
        assert!(dog.gear >= 5 && dog.speed > synchro.speed, "{dog:?}");
        assert!(
            dog.least_plate > 0.8 && synchro.least_plate < 0.1,
            "{dog:?}"
        );
        let quicker = if pedal { 0.0 } else { 0.5 };
        assert!(
            dog.hundred_to_two < synchro.hundred_to_two - quicker,
            "{dog:?}"
        );
        assert!(
            dog.gears < 0.1 * synchro.gears && dog.clutch < 5e-4,
            "{dog:?}"
        );
    }
}

/// Up through the gears flat out on the dog box (with the automatic clutch, and with a
/// clutch pedal bound but up after pulling away), the clutch pulling the engine down to
/// each new gear's speed under the ignition cut is the dogs' work, not an overload: the
/// gears don't wear. Rated below what the engine makes, they still do.
#[test]
fn dog_box_upshifts_leave_the_gears_unworn() {
    let dogs = with_dogs("skerry.2-0");
    let weak = CarSetup {
        engine: crate::physics::drivetrain::EngineSetup {
            gearbox_torque: 120.0,
            ..dogs.engine.clone()
        },
        ..dogs.clone()
    };
    for pedal in [false, true] {
        let run = flat_out_through_the_gears(dogs.clone(), pedal, 14.0, &mut |_| {});
        let abused = flat_out_through_the_gears(weak.clone(), pedal, 14.0, &mut |_| {});
        println!("pedal {pedal}: {run:?}\n  rated 120 N·m: {abused:?}");
        assert!(run.gear >= 5 && run.gears == 0.0, "{run:?}");
        assert!(abused.gears > 1e-3, "{abused:?}");
    }
}
/// Rolling in sixth at 3000 rpm, the H-shifter's lever into the gate of `gate` without
/// the clutch (a pedal bound, up): how much the gear wore and the gear the box is in after.
fn forced_down(setup: CarSetup, gate: i8) -> (f32, i8) {
    let terrain = Terrain::flat();
    let mut car = Car::standing(setup, &terrain);
    let engine = car.setup.engine.clone();
    let speed = 3000.0 / engine.rpm_in(6, 1.0) * car.setup.axle(true).tire.radius;
    let lever = |gate: i8, clutch: f32| DriverInput {
        shifter: Some(gate),
        clutch: Some(clutch),
        traction_control: true,
        abs: true,
        ..default()
    };
    step(&mut car, &terrain, lever(0, 1.0));
    for _ in 0..90 {
        car.rolling(speed);
        step(&mut car, &terrain, lever(6, 1.0));
    }
    for _ in 0..120 {
        car.rolling(speed);
        step(&mut car, &terrain, lever(6, 0.0));
    }
    assert_eq!(car.drivetrain.gear, 6);
    let before = car.drivetrain.gear_wear[gate as usize - 1];
    for _ in 0..60 {
        step(&mut car, &terrain, lever(gate, 0.0));
    }
    let worn = car.drivetrain.gear_wear[gate as usize - 1] - before;
    (worn, car.drivetrain.gear)
}

/// Without synchros a gear always goes in, the clutch up: a step down goes in barely
/// touching the dogs, first slammed in from sixth wears them. The synchro box refuses
/// both without the clutch.
#[test]
fn a_dog_gear_forced_in_far_off_its_speed_wears() {
    let trim = "skerry.2-0";
    let (near, in_fifth) = forced_down(with_dogs(trim), 5);
    let (far, in_first) = forced_down(with_dogs(trim), 1);
    println!("into fifth: {near:e} ({in_fifth}), into first: {far:e} ({in_first})");
    assert_eq!((in_fifth, in_first), (5, 1));
    assert!(near == 0.0 && far > 5e-5, "{near} {far}");
    let stock = CarSetup::of_trim(&crate::catalogue::builtin(), trim).unwrap();
    assert_eq!(forced_down(stock, 5).1, 0);
}

/// The game drives the dog box exactly as the server does: the spec read from the wire,
/// built on the K20R's maps that come with the game, flat out through the gears, and a
/// car built anew taking up the server's word in the middle of an upshift's ignition cut.
#[test]
fn the_game_predicts_dog_box_shifts_as_the_server_drives_them() {
    use crate::net::wire::{decode_with, encode};
    let catalogue = crate::catalogue::builtin();
    let kind = crate::items::Kind::Gearbox;
    let id = "gearbox.k-6-speed-dog-transaxle";
    let spec = crate::fitting::with_part(&catalogue, "skerry.2-0", kind, id);
    let read: crate::spec::CarSpec =
        decode_with(&encode(&spec), Some(&catalogue)).expect("reads back");
    let maps = read
        .stock_maps()
        .expect("the K20R's maps come with the game");
    let terrain = Terrain::flat();
    let spawn = |setup: CarSetup| {
        let mut car = Car::spawn_at(setup, &terrain, -480.0, -480.0, 0.0);
        car.parking_brake = false;
        car
    };
    let mut server = spawn(spec.setup());
    let built = read.setup_with(maps);
    let mut game = spawn(built.clone());
    let mut shifts = 0;
    for i in 0..(10.0 / STEP) as usize {
        shifts += usize::from(i > 180 && i % 150 == 0);
        // (The shifts' counter held on, as a player's game sends it.)
        let input = DriverInput {
            steer: crate::sim::steer_straight(&server, 0.0),
            throttle: 1.0,
            clutch: Some(((120.0 - i as f32) / 96.0).clamp(0.0, 1.0)),
            traction_control: true,
            abs: true,
            ..default()
        }
        .shifting(shifts as i8);
        for car in [&mut server, &mut game] {
            car.drive(&input, STEP);
            step_car(car, &terrain, STEP);
        }
        // Two steps into a shift: a car the game builds anew takes up the server's.
        if i > 180 && i % 150 == 2 {
            game = spawn(built.clone());
            assert!(crate::snapshot::load(
                &mut game,
                &crate::snapshot::save(&server)
            ));
        }
        if i % 120 == 119 {
            assert_eq!(
                crate::snapshot::save(&server),
                crate::snapshot::save(&game),
                "after {} s",
                (i + 1) / 120
            );
        }
    }
    println!("{shifts} shifts, gear {}", server.drivetrain.gear);
    assert!(server.drivetrain.gear >= 5);
}

/// The supercharged 2.0S as it comes: flat out through the gears and on at its top speed
/// for a minute, its factory tune never knocks and wears the engine next to nothing, the
/// dog box shifts without lifting, and neither the clutch (beyond pulling away) nor the
/// gears wear to speak of.
#[test]
fn the_supercharged_formula_car_holds_flat_out() {
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), "skerry.2-0s").unwrap();
    assert!(setup.engine.dogs && setup.engine.build.hardware.supercharger.is_some());
    let run = flat_out_through_the_gears(setup, false, 60.0, &mut |_| {});
    println!("{run:?}");
    assert!(run.gear == 6 && run.speed > 250.0, "{run:?}");
    assert!(run.knock == 0.0 && run.engine < 0.01, "{run:?}");
    // (Traction control eases the throttle in second, more than on the 2.0.)
    assert!(run.least_plate > 0.7, "{run:?}");
    assert!(run.gears < 1e-4 && run.clutch < 1e-4, "{run:?}");
}
