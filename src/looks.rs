//! What can be seen and heard of a car, apart from its simulation: `Looks` (what it's
//! built like, which only changes when it's rebuilt) and `Motion` (what moves, every
//! frame). Visuals and sound only read these, so a car can be drawn and heard just as
//! well when it's simulated somewhere else (another player's car), with its entity's
//! `Transform` as the chassis frame (the centre of mass). A simulated `Car` fills its
//! own every frame.

use bevy::prelude::*;

use crate::audio::{EngineCharacter, EngineRun};
use crate::car::{Car, CarSetup, sync_transforms};
use crate::chassis::CarBuild;
use crate::items::Item;
use crate::physics::collision::Obb;
use crate::physics::engine::families::Layout;
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::suspension::{ArmGeometry, CornerPose};

pub struct LooksPlugin;

impl Plugin for LooksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, show_cars.after(sync_transforms));
    }
}

/// A car others drive through (stopped at a shop, or just left one and still overlapping
/// another car): nothing collides with it, and it's drawn half transparent.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Ghost;

/// A colour an event's round mixes into a car's paint (an infected car's, see "Infected"),
/// its alpha how much: the body's paint only, not its glass, lamps or wheels
/// (`body::Dress::tinted`). The server's word (`ToClient::Tint`), on our car and others'.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Tint(pub crate::events::view::Rgba);

/// What a car is built like, as far as it's seen and heard.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Looks {
    /// The chassis, paint and wheels.
    pub build: CarBuild,
    /// What it's built of (the body's pieces and what's seen under them are made from
    /// it).
    pub car: Item,
    /// Where the body's design frame (on the ground midway between the axles) is in the
    /// chassis frame.
    pub body_offset: Vec3,
    /// Front and rear.
    pub axles: [AxleLooks; 2],
    pub engine: EngineCharacter,
    /// The body as a box in the chassis frame, the car's mass (kg, with half a tank) and
    /// its moments of inertia (kg·m²), for other cars to run into it.
    pub hull: Obb,
    pub mass: f32,
    pub inertia: Vec3,
}

/// An axle's linkage and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxleLooks {
    pub geometry: ArmGeometry,
    /// How far behind the centre of mass it is (m).
    pub z: f32,
    /// The tire's rolling radius (m).
    pub radius: f32,
}

impl Looks {
    pub fn of(setup: &CarSetup) -> Self {
        Self {
            build: setup.build.clone(),
            car: setup.car.clone(),
            body_offset: setup.body_offset,
            axles: Self::axles_of(setup),
            engine: EngineCharacter::of(&setup.engine),
            hull: setup.hull,
            mass: Self::mass_of(setup),
            inertia: setup.inertia,
        }
    }

    fn axles_of(setup: &CarSetup) -> [AxleLooks; 2] {
        let axle = |front: bool| AxleLooks {
            geometry: setup.axle(front).geometry,
            z: if front { setup.front_z } else { setup.rear_z },
            radius: setup.axle(front).tire.radius,
        };
        [axle(true), axle(false)]
    }

    fn mass_of(setup: &CarSetup) -> f32 {
        setup.mass_with(setup.tank.litres / 2.0)
    }

    /// The pose of `corner` (front left, front right, rear left, rear right) as `wheels`
    /// say, in the chassis frame (a live axle's end goes by the other end too).
    pub fn corner_pose(&self, corner: usize, wheels: &[WheelMotion; 4]) -> CornerPose {
        let axle = &self.axles[corner / 2];
        let side = if corner.is_multiple_of(2) { -1.0 } else { 1.0 };
        let (wheel, other) = (&wheels[corner], &wheels[corner ^ 1]);
        (axle.geometry).pose_with(wheel.theta, other.theta, wheel.steer, side, axle.z)
    }
}

/// What's seen and heard of a vehicle that isn't a catalogue car (traffic's lorries): a
/// body model of its own drawn whole in one paint, its wheels on axles of its own, its
/// sound, and its box, mass and inertia, for others to run into. The server sends it in
/// a `Looks`' place (`ToClient::Rig`); its states are a car's (`Motion`: the first front
/// wheel's steer and spin for the steered axle, the first rear wheel's spin for the
/// others).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Rig {
    /// The body model's fingerprint (`ToServer::Model`, as a chassis' `Body::model`).
    pub model: u64,
    /// Its paint (sRGB).
    pub paint: [u8; 3],
    /// Where the model's design frame is in the chassis frame (the centre of mass).
    pub body_offset: Vec3,
    pub axles: Vec<RigAxle>,
    pub engine: EngineCharacter,
    /// Its box in the chassis frame, its mass (kg) and moments of inertia (kg·m²).
    pub hull: Obb,
    pub mass: f32,
    pub inertia: Vec3,
}

/// An axle of a rig: where (along the design frame's z), its track and its wheels' size
/// (m), whether a pair of tires stands at each end, whether it steers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigAxle {
    pub z: f32,
    pub track: f32,
    pub radius: f32,
    pub width: f32,
    pub twin: bool,
    pub steered: bool,
}

/// What another car seen here (a `RemoteCar`) is to run into: its box in the chassis
/// frame, its mass (kg) and moments of inertia (kg·m²), from its `Looks` or `Rig`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Bulk {
    pub hull: Obb,
    pub mass: f32,
    pub inertia: Vec3,
}

impl Bulk {
    pub fn of_looks(looks: &Looks) -> Self {
        Self {
            hull: looks.hull,
            mass: looks.mass,
            inertia: looks.inertia,
        }
    }

    pub fn of_rig(rig: &Rig) -> Self {
        Self {
            hull: rig.hull,
            mass: rig.mass,
            inertia: rig.inertia,
        }
    }
}

/// What moves on a car.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Front left, front right, rear left, rear right.
    pub wheels: [WheelMotion; 4],
    pub engine: EngineRun,
    /// Which of its rear lamps are lit.
    pub lamps: Lamps,
}

/// A car's brake and reverse lamps and its indicators (see `night`), and its horn, worked
/// out from how it's driven, not physics state: lit day or night.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lamps {
    /// The brake pedal is down (the handbrake doesn't count).
    pub braking: bool,
    /// In reverse: a manual's gear −1, an automatic's lever in R.
    pub reversing: bool,
    /// The left and the right indicators are on (both: the hazard lights); each game
    /// blinks them itself.
    pub indicators: [bool; 2],
    /// The horn sounds (heard by every game near: `audio::horns`).
    pub horn: bool,
}

/// How far the brake pedal goes down before the brake lamps light (of full travel).
pub const BRAKE_LAMP_PEDAL: f32 = 0.05;

impl Lamps {
    /// A simulated car's lamps.
    pub fn of(car: &Car) -> Self {
        Self {
            braking: car.controls.brake > BRAKE_LAMP_PEDAL,
            reversing: car.drivetrain.reversing(),
            indicators: car.controls.indicators.lamps(),
            horn: car.controls.horn,
        }
    }

    /// Both indicators on.
    pub const HAZARDS: [bool; 2] = [true; 2];

    /// In one byte, for the wire.
    pub fn bits(self) -> u8 {
        let [left, right] = self.indicators;
        u8::from(self.braking)
            | u8::from(self.reversing) << 1
            | u8::from(left) << 2
            | u8::from(right) << 3
            | u8::from(self.horn) << 4
    }

    pub fn from_bits(bits: u8) -> Self {
        Self {
            braking: bits & 1 != 0,
            reversing: bits & 2 != 0,
            indicators: [bits & 4 != 0, bits & 8 != 0],
            horn: bits & 16 != 0,
        }
    }
}

/// A wheel's suspension, steering and spin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelMotion {
    /// The lower arm's angle (see `ArmGeometry`).
    pub theta: f32,
    /// The steering angle (rad, positive turns left).
    pub steer: f32,
    /// How far it has turned (rad, positive rolls forward). Another car's, as sent, is
    /// modulo `SPIN_PERIOD`: how far it turned between two states is `turned`.
    pub spin: f32,
    /// Its tire has popped (`Tread::popped`): drawn flat, and heard bursting. (Sent in
    /// the state's flags: see `CarState`'s wire.)
    pub flat: bool,
}

/// What a wheel's turn is sent modulo (rad, whole turns, so it's drawn the same): so the
/// wheel mustn't turn half of it between two states a game takes the rate from, some
/// 600 rad/s at the far cars' rate with one state lost.
pub const SPIN_PERIOD: f32 = 128.0 * std::f32::consts::TAU;

impl WheelMotion {
    /// How far a wheel turned from `was` to `to` (rad, spins as sent: the nearest way
    /// modulo `SPIN_PERIOD`).
    pub fn turned(was: f32, to: f32) -> f32 {
        (to - was + SPIN_PERIOD / 2.0).rem_euclid(SPIN_PERIOD) - SPIN_PERIOD / 2.0
    }
}

impl Motion {
    pub fn of(car: &Car) -> Self {
        Self {
            wheels: car.corners.each_ref().map(|corner| WheelMotion {
                theta: corner.theta,
                steer: corner.steer,
                spin: corner.spin,
                flat: corner.tread.popped(),
            }),
            engine: EngineRun::of(&car.drivetrain),
            lamps: Lamps::of(car),
        }
    }

    /// As drawn `ahead` s past the car's last step (see `car::Ahead`): its wheels spun on
    /// as fast as they turn.
    pub fn drawn(car: &Car, ahead: f32) -> Self {
        let mut motion = Self::of(car);
        for (wheel, corner) in motion.wheels.iter_mut().zip(&car.corners) {
            wheel.spin += corner.omega * ahead;
        }
        motion
    }

    /// As it stands parked in a shop's scene: no lamps lit.
    pub fn parked(car: &Car) -> Self {
        Self {
            lamps: Lamps::default(),
            ..Self::of(car)
        }
    }
}

/// How a car really moves (as simulated, or carried on from the server's states): what
/// follows the car's motion rather than where it's drawn reads this (tire smoke, `spray`),
/// since what's drawn glides after a correction (`car::Correction`, remote cars' `Drawn`),
/// which isn't the car sliding.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Moving {
    /// The centre of mass's velocity (m/s, world).
    pub velocity: Vec3,
    /// The angular velocity (rad/s, world).
    pub turning: Vec3,
    /// Each wheel's spin rate (rad/s, positive rolls forward).
    pub rolling: [f32; 4],
}

impl Moving {
    pub fn of(car: &Car) -> Self {
        Self {
            velocity: car.body.velocity,
            turning: car.body.angular_velocity,
            rolling: car.corners.each_ref().map(|corner| corner.omega),
        }
    }
}

/// What a simulated car's `Looks` were made of that they don't hold themselves: its
/// engine's hardware and layout (the sound's `EngineCharacter` is worked out from them).
#[derive(Component)]
pub struct LooksMadeOf {
    hardware: EngineHardware,
    layout: Layout,
}

impl LooksMadeOf {
    fn of(setup: &CarSetup) -> Self {
        Self {
            hardware: setup.engine.build.hardware.clone(),
            layout: setup.engine.parts.family().layout,
        }
    }

    /// Whether `looks`, made with these, are still what `Looks::of(setup)` makes: every
    /// field it reads compared, nothing made (a retune, a swap, wear or a part fitted
    /// that changes any of it shows).
    fn still(&self, looks: &Looks, setup: &CarSetup) -> bool {
        let engine = &setup.engine;
        self.hardware == engine.build.hardware
            && self.layout == engine.parts.family().layout
            && looks.build == setup.build
            && looks.car == setup.car
            && looks.body_offset == setup.body_offset
            && looks.axles == Looks::axles_of(setup)
            && looks.hull == setup.hull
            && looks.mass == Looks::mass_of(setup)
            && looks.inertia == setup.inertia
    }
}

/// Every simulated car shows what it's like and how it moves. Its `Looks` are made again
/// only when what they're made of changed (`LooksMadeOf::still`). Its `Motion` is as drawn
/// at the frame's time (`car::Ahead`).
#[allow(clippy::type_complexity)]
pub fn show_cars(
    mut commands: Commands,
    ahead: Res<crate::car::Ahead>,
    mut cars: Query<(
        Entity,
        &Car,
        Option<&mut Looks>,
        Option<&mut Motion>,
        Option<&mut Moving>,
        Option<&mut LooksMadeOf>,
    )>,
) {
    for (entity, car, looks, motion, moving, made) in &mut cars {
        match (looks, motion, moving) {
            (Some(mut looks), Some(mut motion), Some(mut moving)) => {
                match made {
                    Some(made) if made.still(&looks, &car.setup) => {}
                    Some(mut made) => {
                        looks.set_if_neq(Looks::of(&car.setup));
                        *made = LooksMadeOf::of(&car.setup);
                    }
                    None => {
                        looks.set_if_neq(Looks::of(&car.setup));
                        commands
                            .entity(entity)
                            .try_insert(LooksMadeOf::of(&car.setup));
                    }
                }
                *motion = Motion::drawn(car, ahead.time());
                *moving = Moving::of(car);
            }
            _ => {
                commands.entity(entity).insert((
                    Looks::of(&car.setup),
                    Motion::drawn(car, ahead.time()),
                    Moving::of(car),
                    LooksMadeOf::of(&car.setup),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::DriverInput;
    use crate::terrain::Terrain;

    /// A car of `trim` standing on flat ground, the parking brake off.
    fn standing(trim: &str) -> Car {
        let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("the trim");
        Car::standing(setup, &Terrain::flat())
    }

    /// The lamps after a step driven with `input`.
    fn after(car: &mut Car, input: DriverInput) -> Lamps {
        car.drive(&input, 1.0 / 120.0);
        Motion::of(car).lamps
    }

    fn brake(brake: f32) -> DriverInput {
        DriverInput { brake, ..default() }
    }

    fn shift(car: &Car, shift: i8) -> DriverInput {
        DriverInput::for_car(car).shifting(shift)
    }

    /// A car's looks are made again when anything they're made of changes, and only then.
    #[test]
    fn looks_are_made_again_when_what_they_are_made_of_changes() {
        let setup = standing("harlow.5-0").setup;
        let (looks, made) = (Looks::of(&setup), LooksMadeOf::of(&setup));
        assert!(made.still(&looks, &setup));
        type Change = fn(&mut CarSetup);
        let changes: [(&str, Change); 6] = [
            ("paint", |s| s.build.paint += 1),
            ("exhaust", |s| {
                s.engine.build.hardware.exhaust.pipe_area *= 1.2;
            }),
            ("turbo", |s| s.engine.build.hardware.turbo = None),
            ("tank", |s| s.tank.litres += 10.0),
            ("tires", |s| s.front.tire.radius += 0.01),
            ("hull", |s| s.hull.half.x += 0.01),
        ];
        for (what, change) in changes {
            let mut changed = setup.clone();
            change(&mut changed);
            let differs = Looks::of(&changed) != looks;
            assert_eq!(made.still(&looks, &changed), !differs, "{what}");
        }
    }

    #[test]
    fn brake_and_reverse_lamps_follow_the_pedal_and_the_gear() {
        for trim in ["harlow.5-0", "harlow.5-0-auto"] {
            let mut car = standing(trim);
            let none = Lamps::default();
            assert_eq!(after(&mut car, DriverInput::default()), none, "{trim}");
            // A touch of the pedal isn't braking; pressed it is; the handbrake isn't.
            assert_eq!(after(&mut car, brake(0.02)), none, "{trim}");
            let braking = Lamps {
                braking: true,
                ..default()
            };
            assert_eq!(after(&mut car, brake(0.4)), braking, "{trim}");
            let handbrake = DriverInput {
                handbrake: Some(1.0),
                ..default()
            };
            assert_eq!(after(&mut car, handbrake), none, "{trim}");
            // Into reverse: a manual's gear −1, an automatic's lever back to R.
            let presses = car.drivetrain.presses_to(&car.setup.engine, -1);
            assert_ne!(presses, 0, "{trim}");
            let input = shift(&car, presses);
            let lamps = after(&mut car, input);
            assert!(lamps.reversing && !lamps.braking, "{trim}: {lamps:?}");
            let lamps = after(&mut car, brake(1.0));
            assert!(lamps.reversing && lamps.braking, "{trim}: {lamps:?}");
            // Out of reverse again.
            let input = shift(&car, -presses.signum());
            assert!(!after(&mut car, input).reversing, "{trim}");
        }
    }

    #[test]
    fn lamps_go_in_a_byte_and_parked_cars_show_none() {
        for bits in 0..16 {
            let lamps = Lamps::from_bits(bits);
            assert_eq!(lamps.bits(), bits);
            assert_eq!(Lamps::from_bits(lamps.bits()), lamps);
        }
        let hazards = Lamps {
            indicators: Lamps::HAZARDS,
            ..default()
        };
        assert_eq!(Lamps::from_bits(hazards.bits()), hazards);
        assert_eq!(hazards.bits(), 12);
        let mut car = standing("harlow.5-0");
        assert!(after(&mut car, brake(1.0)).braking);
        assert_eq!(Motion::parked(&car).lamps, Lamps::default());
    }
}
