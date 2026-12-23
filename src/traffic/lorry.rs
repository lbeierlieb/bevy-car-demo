//! Lorries (user's decisions: on the motorway's carriageways only, never taking an exit,
//! leaving the map at its ends; slower than cars, keeping right; a model of their own, a
//! made-up articulated lorry without a brand, `tools/models/lorry.py`).
//!
//! A lorry is a `TrafficCar` that isn't a catalogue car: it's driven as one rigid body
//! (the tractor and its trailer one box, the real lorry's size, so the drafting wake and
//! crashes take it whole), its front axle the steered one and its rear one as far
//! behind the middle, and others see it as a `Rig` (its model, paint, wheels, sound,
//! box) where a car has `Looks`. Its driver (`Temperament::lorry`) goes `LORRY_SPEED` at
//! most, pulls away and brakes gently and never moves left; its route goes only along
//! carriageways (`Driver::ways`) and ends where they do.

use super::*;
use crate::audio::{EngineCharacter, EngineRun, ExhaustSound};
use crate::looks::{Rig, RigAxle};
use crate::physics::engine::families::Layout;

/// Its length, width and height (m), its mass (kg, half laden), its centre of mass
/// (from the middle of its length on the ground, along the design frame: behind it, the
/// trailer's load).
const LENGTH: f32 = 16.5;
const WIDTH: f32 = 2.55;
const HEIGHT: f32 = 4.0;
const MASS: f32 = 30_000.0;
const CENTRE: Vec3 = Vec3::new(0.0, 1.5, 1.0);
/// Its wheels' radius (m), and its engine's idle (rpm).
pub(super) const RADIUS: f32 = 0.52;
pub(super) const IDLE: f32 = 600.0;
/// Its axles as the model has them (`tools/models/lorry.py`): back from the front bumper
/// (m), track (m), tire width (m), twin tires, steered.
const AXLES: [(f32, f32, f32, bool, bool); 5] = [
    (1.4, 2.05, 0.315, false, true),
    (5.1, 1.84, 0.3, true, false),
    (10.9, 2.04, 0.385, false, false),
    (12.2, 2.04, 0.385, false, false),
    (13.5, 2.04, 0.385, false, false),
];
/// What its engine sounds like: a turbo-diesel six of about 13 litres, well muffled.
pub(super) const ENGINE: EngineCharacter = EngineCharacter {
    layout: Layout::Inline6,
    exhaust: ExhaustSound {
        muffle: 0.85,
        bore: 1.6,
        header: 90.0,
        turbine: 1.0,
        turbos: 1.0,
        vented: 0.0,
        carburetted: 0.0,
        surges: 0.0,
        diesel: 1.0,
    },
    turbo_limit: 9_000.0,
    displacement: 0.0128,
    whine: 0.0,
    leaves: Vec3::ZERO,
};
/// Its paints (sRGB) and how often each: mostly white, some grey, a few darker ones (a
/// neutral livery, no names).
const PAINTS: [([u8; 3], f32); 6] = [
    ([236, 236, 232], 5.0),
    ([196, 199, 202], 2.0),
    ([150, 154, 158], 1.0),
    ([38, 58, 96], 0.7),
    ([112, 30, 28], 0.6),
    ([52, 74, 56], 0.5),
];

/// The front axle's distance from the middle (m): the rigid body's rear one is as far
/// behind it.
fn half_base() -> f32 {
    LENGTH / 2.0 - AXLES[0].0
}

impl TrafficCar {
    /// A lorry with its front axle `s` along the carriageway `leg`'s lane, driving off at
    /// its speed, in a paint picked by `rng`.
    pub(super) fn lorry(
        (network, terrain): (&Network, &Terrain),
        leg: Leg,
        s: f32,
        rng: &mut Rng,
    ) -> Self {
        let paint = PAINTS[rng.pick(PAINTS.iter().map(|p| p.1))].0;
        let seed = rng.0;
        let mut car = parked(paint);
        let shifter = Shifter::new(Powertrain::lorry(), Temperament::lorry().eager);
        let world = (network, terrain);
        car.drive_off(world, (leg, s), Temperament::lorry(), (seed, shifter));
        car
    }
}

/// A lorry in `paint` without a driver, at the origin.
fn parked(paint: [u8; 3]) -> TrafficCar {
    let wheels = Wheels {
        wheelbase: 2.0 * half_base(),
        track: [AXLES[0].1, AXLES[3].1],
        radius: [RADIUS; 2],
        width: [AXLES[0].2, AXLES[3].2],
    };
    let hull = Obb {
        center: Vec3::new(0.0, HEIGHT / 2.0, 0.0),
        axes: [Vec3::X, Vec3::Y, Vec3::Z],
        half: Vec3::new(WIDTH, HEIGHT, LENGTH) / 2.0,
    };
    let inertia = RigidBody::box_inertia(MASS, Vec3::new(WIDTH, 2.5, LENGTH));
    let mut body = RigidBody::new(Vec3::ZERO, Quat::IDENTITY, MASS, inertia);
    body.center = CENTRE;
    TrafficCar {
        id: 0,
        crashed: false,
        chassis: 0,
        paint: 0,
        rig: Some(rig(paint, &hull, &body)),
        kind: Kind::Lorry,
        body,
        hull,
        wheels,
        driver: None,
        work: None,
        rolled: 0.0,
        steer: 0.0,
        still: 0.0,
        gone: false,
        broken: false,
    }
}

/// A lorry's rig in its first paint.
#[cfg(test)]
pub(super) fn a_rig() -> Rig {
    parked(PAINTS[0].0).rig.expect("a lorry's")
}

/// What others see of a lorry in `paint` with `hull` and `body`.
fn rig(paint: [u8; 3], hull: &Obb, body: &RigidBody) -> Rig {
    let body_offset = -body.center;
    let mut hull = *hull;
    hull.center += body_offset;
    Rig {
        model: crate::catalogue::models::fingerprint("lorry"),
        paint,
        body_offset,
        axles: (AXLES.iter())
            .map(|&(s, track, width, twin, steered)| RigAxle {
                z: s - LENGTH / 2.0,
                track,
                radius: RADIUS,
                width,
                twin,
                steered,
            })
            .collect(),
        engine: ENGINE,
        hull,
        mass: body.mass,
        inertia: body.inertia,
    }
}

/// A lorry's engine idling, its driver gone.
pub(super) fn idling() -> EngineRun {
    EngineRun {
        running: true,
        rpm: IDLE,
        fill: crate::physics::drivetrain::fill_for(0.0),
        turbo_speed: 0.0,
        diverted: 0.0,
        dead: 0,
        cut: false,
    }
}

impl Temperament {
    /// A lorry's driver: `LORRY_SPEED` at most, gentle, a long gap, staying in the right
    /// lane (user's decision: slower, keeping right; never passing is ours).
    pub(super) fn lorry() -> Self {
        Self {
            speed: 1.0,
            top: LORRY_SPEED,
            time_gap: LORRY_GAP,
            acceleration: LORRY_ACCELERATION,
            braking: LORRY_BRAKING,
            stays_right: true,
            ..Self::keen(KEEN.0)
        }
    }
}
