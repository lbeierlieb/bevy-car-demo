//! Vehicle physics, independent of Bevy's ECS: a rigid-body chassis, corners on wishbones,
//! struts, single arms or a live axle, a Magic Formula tire, and a mean-value engine with its ECU, clutch and gearbox.

pub mod brakes;
pub mod collision;
pub mod drivetrain;
pub mod engine;
pub mod fuel;
pub mod rigid_body;
pub mod surface;
pub mod suspension;
pub mod tire;

/// Gravity's acceleration (m/s²), and as a vector (y up).
pub const G: f32 = 9.81;
pub const GRAVITY: bevy::math::Vec3 = bevy::math::Vec3::new(0.0, -G, 0.0);
