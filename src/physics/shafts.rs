//! Drive shafts and prop shafts as parts: what their files say, and what meets what along the
//! drive. A shaft goes on by its two ends (the splines or the flange there, by name: the gearbox's
//! or axle drive's on one side, the hub's or the axle drive's on the other), is as long as it's
//! made, give or take what its joints let it slide, and takes so much torque for good
//! (`Drivetrain::load_shafts`).

/// A pair of drive shafts, from a gearbox's differential or an axle drive's to an axle's hubs.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct DriveShafts {
    /// The most torque each takes for good (N·m).
    pub torque: f32,
    /// The splines at its inner end, and those of the hubs it goes into.
    pub gearbox: String,
    pub hub: String,
}

/// A prop shaft, from a gearbox's output (its own or a transfer output) to an axle drive.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct PropShaft {
    pub torque: f32,
    /// The flanges at its two ends.
    pub gearbox: String,
    pub axle: String,
}

/// An axle drive: the ring gear and the pinion (the final drive: how much it gears down is its
/// size's, `items::Size::Ratio`) in a housing of their own, with a place for a differential. At the
/// rear axle of a car whose gearbox is elsewhere, or at the front of a rear-engined one.
#[derive(Clone, Debug, PartialEq)]
pub struct AxleDrive {
    /// The flange its pinion has for a prop shaft, and the splines of its drive shafts.
    pub prop_shaft: String,
    pub drive_shafts: String,
}

impl DriveShafts {
    pub fn fine(&self) -> bool {
        self.torque.is_finite() && self.torque > 0.0
    }
}

impl PropShaft {
    pub fn fine(&self) -> bool {
        self.torque.is_finite() && self.torque > 0.0
    }
}
