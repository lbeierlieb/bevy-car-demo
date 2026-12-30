//! The physics gives the same bits on every platform: a drive over Gerach, natively and
//! built for the web (`wasm32-unknown-unknown`, run under node), ends in the same hash of
//! every step's state. That is what lets the web's prediction agree with the native
//! server (see "Server authority" in `src/net/CLAUDE.md`). Natively it runs with the
//! other tests; on the web:
//! `cargo test --profile release-dev --target wasm32-unknown-unknown --lib same_bits`
//! with `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner` and node on
//! the path (`check.sh` runs the native one, `check.sh web` this).

use bevy::prelude::*;

use super::{STEP, step_car};
use crate::car::{Button, Car, CarSetup, DriverInput};
use crate::maths;
use crate::terrain::{Spawn, Terrain};

/// The hash of every step's state in `drive`, the same on every platform. Any change to
/// what a car does moves it: take the new one from the native run (it prints it), and the
/// web's run must then agree.
const HASH: u64 = 0x9af0_6134_a6a4_7b64;
/// The same in the rain on a cold morning (`sim::weather::held`): the climate's clock,
/// the wetness and the temperatures in the step.
const RAIN_HASH: u64 = 0x72a8_55b7_4a4f_103d;

/// Steps driven: 30 s.
const STEPS: usize = 3600;

/// A drive on Gerach's roads with the default car: starting the engine, pulling away
/// through the gears, braking hard, weaving, the handbrake in a turn. The inputs follow
/// the road (`Terrain::drive_spot`), so the road lookups count too. FNV-1a over every
/// step's `snapshot::save`. In `climate` (none: the reference conditions).
fn drive(climate: Option<crate::weather::Climate>) -> (u64, f32) {
    let terrain = Terrain::baked();
    let (p, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
    let mut car = Car::spawn_at(CarSetup::default(), &terrain, p.x, p.y, yaw);
    if let Some(climate) = climate {
        car.into_climate(climate, true);
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let (mut aim, mut distance, mut shifts) = (p, 0.0, 0);
    for step in 0..STEPS {
        let t = step as f32 * STEP;
        let forward = (car.body.rotation * Vec3::NEG_Z).xz().normalize_or_zero();
        if step % 12 == 0 {
            let ahead = car.body.position.xz() + 12.0 * forward;
            aim = (terrain.drive_spot(ahead, forward)).map_or(ahead, |(spot, _)| spot);
        }
        let to = (aim - car.body.position.xz()).normalize_or_zero();
        let speed = car.forward_speed();
        // Pulling away and up the gears by the revs; a hard stop at 10 s; a weave.
        let target = if t < 10.0 { 25.0 } else { 14.0 };
        let mut input = DriverInput {
            steer: -(2.0 * forward.perp_dot(to)).clamp(-1.0, 1.0),
            throttle: (0.4 + 0.3 * (target - speed)).clamp(0.0, 1.0),
            brake: (0.3 * (speed - target - 2.0)).clamp(0.0, 1.0),
            ignition_held: !car.drivetrain.running && t < 2.0,
            traction_control: true,
            abs: true,
            ..DriverInput::for_car(&car)
        };
        if (10.0..12.0).contains(&t) {
            (input.throttle, input.brake) = (0.0, 1.0);
        }
        if (16.0..22.0).contains(&t) {
            input.steer = (input.steer + 0.4 * maths::sin(t * 2.5)).clamp(-1.0, 1.0);
        }
        if (25.0..25.8).contains(&t) {
            (input.throttle, input.handbrake_held) = (0.3, true);
            input.steer = 1.0;
        }
        // Up a gear past 5500 rpm, down below 2000 (first from neutral at 1 s).
        let rpm = car.drivetrain.rpm;
        let gear = car.drivetrain.selected_gear();
        let wanted = if t < 1.0 {
            0
        } else if gear == 0 || rpm > 5500.0 {
            1
        } else if rpm < 2000.0 && gear > 1 {
            -1
        } else {
            0
        };
        if wanted != 0 && step % 30 == 0 {
            input = input.shifting(wanted);
            shifts += 1;
        }
        if t > 26.0 && step % 240 == 0 {
            input = input.pressing(Button::IndicateLeft, 1);
        }
        car.drive(&input, STEP);
        step_car(&mut car, &terrain, STEP);
        distance += speed.abs() * STEP;
        for byte in crate::snapshot::save(&car) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    assert!(shifts > 3, "{shifts} shifts");
    (hash, distance)
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_drive_has_the_same_bits_everywhere() {
    let (hash, distance) = drive(None);
    println!("drove {distance:.0} m: hash {hash:#018x}");
    assert!(distance > 200.0, "drove only {distance} m");
    assert_eq!(hash, HASH, "the drive's state differs: {hash:#018x}");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_drive_in_the_rain_has_the_same_bits_everywhere() {
    let rain = super::weather::held(crate::weather::Kind::Rain, true);
    let (hash, distance) = drive(Some(rain));
    println!("drove {distance:.0} m in the rain: hash {hash:#018x}");
    assert!(distance > 200.0, "drove only {distance} m");
    assert_eq!(hash, RAIN_HASH, "the drive's state differs: {hash:#018x}");
}

/// The hash of the ground's surfaces over Baunach (`surfaces`), the same on every
/// platform: take the new one from the native run when the map changes.
const SURFACES: u64 = 0x45e6_8ae6_c4c0_16cb;

/// The surface at points all over Baunach's old town (the villages' ground at half a
/// metre, `format::village`, among the rest), off any grid: FNV-1a over them.
fn surfaces() -> u64 {
    let terrain = Terrain::baked();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for j in 0..800 {
        for i in 0..800 {
            let (x, z) = (
                300.0 + i as f32 * 0.5 + 0.13,
                2740.0 + j as f32 * 0.5 + 0.37,
            );
            hash = (hash ^ terrain.surface(x, z) as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn the_ground_has_the_same_surfaces_everywhere() {
    let hash = surfaces();
    println!("surfaces: hash {hash:#018x}");
    assert_eq!(hash, SURFACES, "the surfaces differ: {hash:#018x}");
}
