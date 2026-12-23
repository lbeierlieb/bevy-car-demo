//! Tractors (user's decisions: rare; slow on the roads, where other traffic overtakes
//! them; now and then one works a field, `fields.rs`; a model of their own, a made-up
//! farm tractor without a brand, `tools/models/tractor.py`).
//!
//! A tractor is a `TrafficCar` that isn't a catalogue car, as a lorry is (`lorry.rs`):
//! one rigid box, its front axle the steered one, seen by others as a `Rig`. On the roads
//! its driver (`Temperament::tractor`) goes `TRACTOR_SPEED` at most, gently; its route
//! never goes onto the motorway or its ramps (`may_drive`). It appears on country roads
//! with fields beside them (`among_fields`), seldom (`TRACTOR_SHARE`, `ROAD_TRACTORS`).
//! A field tractor carries a cultivator (`tractor_cultivator.py`), and keeps it on the
//! road: its box is longer behind (the following gaps take the box as centred midway
//! between the axles, so others keep a little less room behind it than they think).

use super::*;
use crate::audio::{EngineCharacter, EngineRun, ExhaustSound};
use crate::looks::RigAxle;
use crate::physics::engine::families::Layout;
use crate::terrain::RoadClass;
use crate::terrain::format::class;

/// Its axles' distance (m) and the front and rear wheels' radius and width (m), their
/// track (m), as the model has them (`tools/models/tractor.py`).
pub(super) const WHEELBASE: f32 = 2.6;
pub(super) const FRONT_RADIUS: f32 = 0.62;
const FRONT_WIDTH: f32 = 0.42;
pub(super) const RADIUS: f32 = 0.85;
const WIDTH: f32 = 0.58;
const TRACK: f32 = 1.85;
/// Its box: from its front ahead of the front axle and back behind the rear one, without
/// and with the cultivator (m); its width without and with it, its height (m).
const FRONT: f32 = 1.25;
const BACK: [f32; 2] = [0.75, 2.75];
const BODY_WIDTH: [f32; 2] = [2.45, 3.0];
const HEIGHT: f32 = 3.05;
/// Its mass (kg) without and with the cultivator, and its centre of mass (from midway
/// between the axles on the ground, along the design frame).
const MASS: [f32; 2] = [6_500.0, 7_600.0];
const CENTRE: [Vec3; 2] = [Vec3::new(0.0, 1.0, 0.3), Vec3::new(0.0, 1.0, 0.6)];
/// Its engine's idle (rpm).
pub(super) const IDLE: f32 = 800.0;
/// What its engine sounds like: a turbo-diesel four of about 4.5 litres through an
/// upright pipe.
pub(super) const ENGINE: EngineCharacter = EngineCharacter {
    layout: Layout::Inline4,
    exhaust: ExhaustSound {
        muffle: 0.6,
        bore: 1.2,
        header: 60.0,
        turbine: 0.6,
        turbos: 1.0,
        vented: 0.0,
        carburetted: 0.0,
        surges: 0.0,
        diesel: 1.0,
    },
    turbo_limit: 10_000.0,
    displacement: 0.0045,
    whine: 0.0,
    leaves: Vec3::ZERO,
};
/// Its paints (sRGB) and how often each: farm colours, none a maker's (a green, a red, a
/// blue, an olive, a grey, an orange).
const PAINTS: [([u8; 3], f32); 6] = [
    ([58, 104, 60], 3.0),
    ([150, 36, 30], 3.0),
    ([46, 78, 128], 2.0),
    ([112, 116, 72], 1.0),
    ([176, 178, 172], 1.0),
    ([196, 112, 36], 1.0),
];

/// Whether a tractor may drive along `edge`: anywhere but the motorway and its ramps.
pub(super) fn may_drive(edge: &network::Edge) -> bool {
    !edge.carriageway && edge.class != RoadClass::Motorway
}

/// Whether a road at `p` going `direction` has fields (or meadows) beside it: country
/// for tractors.
pub(super) fn among_fields(terrain: &Terrain, p: Vec2, direction: Vec2) -> bool {
    let right = Vec2::new(-direction.y, direction.x);
    [-20.0, -12.0, 12.0, 20.0].iter().any(|&d| {
        let q = p + right * d;
        (class::FARMLAND..=class::MEADOW).contains(&terrain.land_class(q.x, q.y))
    })
}

impl TrafficCar {
    /// A tractor (`implement`: carrying the cultivator) with its front axle `s` along
    /// `leg`'s lane, driving off at its speed, in a paint picked by `rng`.
    pub(super) fn tractor(
        world: (&Network, &Terrain),
        (leg, s): (Leg, f32),
        implement: bool,
        rng: &mut Rng,
    ) -> Self {
        let mut car = tractor(paint(rng), implement);
        let seed = rng.0;
        let shifter = Shifter::new(Powertrain::tractor(), Temperament::tractor().eager);
        car.drive_off(world, (leg, s), Temperament::tractor(), (seed, shifter));
        car
    }
}

/// A tractor's paint, picked by `rng`.
pub(super) fn paint(rng: &mut Rng) -> [u8; 3] {
    PAINTS[rng.pick(PAINTS.iter().map(|p| p.1))].0
}

/// A tractor in `paint` (carrying the cultivator if `implement`) without a driver, at the
/// origin.
pub(super) fn tractor(paint: [u8; 3], implement: bool) -> TrafficCar {
    let i = usize::from(implement);
    let wheels = Wheels {
        wheelbase: WHEELBASE,
        track: [TRACK; 2],
        radius: [FRONT_RADIUS, RADIUS],
        width: [FRONT_WIDTH, WIDTH],
    };
    // From its front, ahead of the front axle (-z), to its back.
    let (front, back) = (-(WHEELBASE / 2.0 + FRONT), WHEELBASE / 2.0 + BACK[i]);
    let hull = Obb {
        center: Vec3::new(0.0, HEIGHT / 2.0, (front + back) / 2.0),
        axes: [Vec3::X, Vec3::Y, Vec3::Z],
        half: Vec3::new(BODY_WIDTH[i], HEIGHT, back - front) / 2.0,
    };
    let size = Vec3::new(BODY_WIDTH[0], 2.0, back - front);
    let inertia = RigidBody::box_inertia(MASS[i], size);
    let mut body = RigidBody::new(Vec3::ZERO, Quat::IDENTITY, MASS[i], inertia);
    body.center = CENTRE[i];
    let body_offset = -body.center;
    let mut box_ = hull;
    box_.center += body_offset;
    let name = if implement {
        "tractor_cultivator"
    } else {
        "tractor"
    };
    let axle = |z: f32, radius: f32, width: f32, steered: bool| RigAxle {
        z,
        track: TRACK,
        radius,
        width,
        twin: false,
        steered,
    };
    let rig = Rig {
        model: crate::catalogue::models::fingerprint(name),
        paint,
        body_offset,
        axles: vec![
            axle(-WHEELBASE / 2.0, FRONT_RADIUS, FRONT_WIDTH, true),
            axle(WHEELBASE / 2.0, RADIUS, WIDTH, false),
        ],
        engine: ENGINE,
        hull: box_,
        mass: body.mass,
        inertia: body.inertia,
    };
    TrafficCar {
        id: 0,
        crashed: false,
        chassis: 0,
        paint: 0,
        rig: Some(rig),
        kind: Kind::Tractor,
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

/// A tractor's rig in its first paint (with the cultivator if `implement`).
#[cfg(test)]
pub(super) fn a_rig(implement: bool) -> Rig {
    tractor(PAINTS[0].0, implement).rig.expect("a tractor's")
}

/// A tractor's engine idling, its driver gone.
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
    /// A tractor's driver on the road: `TRACTOR_SPEED` at most, gentle, taking bends
    /// slowly (user's decision: slow; the numbers are guesses).
    pub(super) fn tractor() -> Self {
        Self {
            speed: 1.0,
            top: TRACTOR_SPEED,
            acceleration: TRACTOR_ACCELERATION,
            braking: TRACTOR_BRAKING,
            cornering: 0.8 * CORNERING,
            stays_right: true,
            ..Self::keen(KEEN.0)
        }
    }
}
