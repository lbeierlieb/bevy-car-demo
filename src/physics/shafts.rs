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
    /// How thick each is, and how wide and how long its joints are (mm).
    pub diameter: f32,
    pub joints: [f32; 2],
    /// The left one's length between its joints' middles and the right one's, as short and as long
    /// as the inner joint slides (mm).
    pub reach: [[f32; 2]; 2],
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
    /// How thick its tube is, and its length between its joints' middles, as short and as long as
    /// it slides (mm).
    pub diameter: f32,
    pub reach: [f32; 2],
}

/// An axle drive: the ring gear and the pinion (the final drive: how much it gears down is its
/// size's, `items::Size::Ratio`) in a housing of their own, with a place for a differential. At the
/// rear axle of a car whose gearbox is elsewhere, or at the front of a rear-engined one.
#[derive(Clone, Debug, PartialEq)]
pub struct AxleDrive {
    /// The flange its pinion has for a prop shaft, and the splines of its drive shafts.
    pub prop_shaft: String,
    pub drive_shafts: String,
    pub case: AxleCase,
}

/// An axle drive's housing (mm): how wide it is between its drive shafts, how high, and how far its
/// pinion's flange is from the axle.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct AxleCase {
    pub wide: f32,
    pub high: f32,
    pub nose: f32,
}

impl AxleCase {
    pub fn fine(&self) -> bool {
        (100.0..=700.0).contains(&self.wide)
            && (80.0..=500.0).contains(&self.high)
            && (50.0..=600.0).contains(&self.nose)
    }
}

/// Whether a shaft of `diameter` with a length of `reach` (mm) is one.
fn made(diameter: f32, reach: &[f32; 2]) -> bool {
    let [short, long] = *reach;
    (10.0..=150.0).contains(&diameter) && short >= 50.0 && short < long && long <= 4000.0
}

impl DriveShafts {
    pub fn fine(&self) -> bool {
        self.torque.is_finite()
            && self.torque > 0.0
            && self.reach.iter().all(|reach| made(self.diameter, reach))
            && self.joints.iter().all(|mm| (20.0..=250.0).contains(mm))
    }
}

impl PropShaft {
    pub fn fine(&self) -> bool {
        self.torque.is_finite() && self.torque > 0.0 && made(self.diameter, &self.reach)
    }
}
