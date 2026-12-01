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
    /// A police car: drawn with a police livery and a flashing light bar (`livery`).
    pub police: bool,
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
        let axle = |front: bool| AxleLooks {
            geometry: setup.axle(front).geometry,
            z: if front { setup.front_z } else { setup.rear_z },
            radius: setup.axle(front).tire.radius,
        };
        Self {
            build: setup.build.clone(),
            car: setup.car.clone(),
            body_offset: setup.body_offset,
            axles: [axle(true), axle(false)],
            engine: EngineCharacter::of(&setup.engine),
            hull: setup.hull,
            mass: setup.mass_with(setup.tank.litres / 2.0),
            inertia: setup.inertia,
            police: false,
        }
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

/// What moves on a car.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Front left, front right, rear left, rear right.
    pub wheels: [WheelMotion; 4],
    pub engine: EngineRun,
}

/// A wheel's suspension, steering and spin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelMotion {
    /// The lower arm's angle (see `ArmGeometry`).
    pub theta: f32,
    /// The steering angle (rad, positive turns left).
    pub steer: f32,
    /// How far it has turned (rad, positive rolls forward).
    pub spin: f32,
}

impl Motion {
    pub fn of(car: &Car) -> Self {
        Self {
            wheels: car.corners.each_ref().map(|corner| WheelMotion {
                theta: corner.theta,
                steer: corner.steer,
                spin: corner.spin,
            }),
            engine: EngineRun::of(&car.drivetrain),
        }
    }
}

/// Every simulated car shows what it's like and how it moves.
pub fn show_cars(
    mut commands: Commands,
    mut cars: Query<(Entity, &Car, Option<&mut Looks>, Option<&mut Motion>)>,
) {
    for (entity, car, looks, motion) in &mut cars {
        match (looks, motion) {
            (Some(mut looks), Some(mut motion)) => {
                // Whether it's a police car isn't in its setup: kept as it was.
                let new = Looks {
                    police: looks.police,
                    ..Looks::of(&car.setup)
                };
                looks.set_if_neq(new);
                *motion = Motion::of(car);
            }
            _ => {
                commands
                    .entity(entity)
                    .insert((Looks::of(&car.setup), Motion::of(car)));
            }
        }
    }
}
