//! The rocket's shell as it fits a car (shared by the server's flight and the game's
//! drawing): one model for every car (`tools/models/rocket.py`), built round a reference
//! box (`REFERENCE`) and stretched to each car's box (`Fit`): from the ground to the top
//! of its hull, as wide and long as its hull.

use bevy::prelude::*;

use crate::physics::collision::Obb;

/// The reference box's half sizes (m, the model's frame: x right, y up, forward −z), its
/// middle the model's origin; `rocket.py` has the same.
pub const REFERENCE: Vec3 = Vec3::new(0.9, 0.72, 2.2);
/// The shell's ends (m, reference): the nozzle's end behind (+z) and the nose's tip ahead.
pub const TAIL: f32 = 3.25;
pub const NOSE: f32 = -4.2;
/// The cross-section: a circle about this height (m, reference) of this radius, cut flat
/// by the floor (the box's bottom).
pub const AXIS: f32 = 0.05;
pub const RADIUS: f32 = 1.25;
/// The petals' hinges (reference): the lower petals' on the floor's edges, the upper
/// petals' on the lower petals' top edges (angles round the axis from +x, counter-clockwise
/// seen from behind; the left petals' mirrored).
pub const LOWER_HINGE: f32 = -0.66365;
pub const UPPER_HINGE: f32 = 0.4538;
/// The parachute's lines meet this far over the box's middle (m, reference), and the
/// chute's size goes by the car's length.
pub const RISERS: f32 = 1.4;

/// The shell stretched to a car: the box's middle and half sizes in the chassis frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub center: Vec3,
    pub half: Vec3,
}

impl Fit {
    /// For a car of `hull` whose ground is at `body_offset`'s height (the design frame, on
    /// the ground midway between the axles, in the chassis frame).
    pub fn of(hull: &Obb, body_offset: Vec3) -> Self {
        let ground = body_offset.y;
        let top = hull.center.y + hull.half.y;
        let (bottom, top) = (ground, top.max(ground + 0.5));
        Self {
            center: Vec3::new(hull.center.x, (bottom + top) / 2.0, hull.center.z),
            half: Vec3::new(hull.half.x, (top - bottom) / 2.0, hull.half.z),
        }
    }

    /// The model's stretch: each axis' half size over the reference's.
    pub fn scale(&self) -> Vec3 {
        self.half / REFERENCE
    }

    /// The model's place in the chassis frame.
    pub fn transform(&self) -> Transform {
        Transform::from_translation(self.center).with_scale(self.scale())
    }

    /// Where the shell's tail meets the ground, in the chassis frame: the rocket rears up
    /// about it.
    pub fn pivot(&self) -> Vec3 {
        self.center + Vec3::new(0.0, -self.half.y, TAIL * self.scale().z)
    }

    /// How long the shell is (m).
    pub fn length(&self) -> f32 {
        (TAIL - NOSE) * self.scale().z
    }
}
