//! Rims and tires: their sizes, which tire goes on which rim, what fits under a car, and
//! what they weigh.
//!
//! A tire size is written the usual way, `205/55 R16`: 205 mm wide, its sidewall 55 % of
//! that high, on a 16" rim. A rim is a diameter and a width (in inches). Each axle of a car
//! has its own rims and tires, of a compound in the catalogue's `compounds`.
//!
//! A rim is bolted to a hub: its pattern (`Bolts`) is the hub's, its bore goes over the hub's
//! centre, and its offset (ET) says how far its middle is inside of where it meets the hub:
//! less offset, and the wheel stands further out.

use crate::maths;
pub use crate::physics::tire::RIM_GRIP;
use crate::physics::tire::{Compound, GRIP, RELAXATION, RIM_FLANGE, ROLLING, TireParams};

/// Metres in an inch.
const INCH: f32 = 0.0254;
/// A tire's mass per area (kg/m²) of its tread (width times circumference) and of its
/// sidewalls (both rings between the rim and the tread).
const TREAD_MASS: f32 = 19.0;
const SIDEWALL_MASS: f32 = 2.8;
/// A rim's moment of inertia over its mass times its bead seat radius squared: most of its
/// mass is in the barrel, the spokes are inside.
const RIM_INERTIA: f32 = 0.65;
/// How far in from the outside the tread's mass is, as a share of the radius.
const TREAD_DEPTH: f32 = 0.95;
/// The load a tire is made for (see `TireParams::nominal_load`) per metre of its width, on
/// a tire of `DESIGN_DIAMETER`; it grows with the root of the diameter (a longer contact
/// patch).
const DESIGN_LOAD: f32 = 14_500.0;
const DESIGN_DIAMETER: f32 = 0.64;
/// The tire the carcass figures are for: its width (m) and sidewall (%). A wider tire is
/// stiffer and rolls heavier (with the root of the width); a lower sidewall is stiffer
/// and peaks at a smaller slip angle.
const REFERENCE_WIDTH: f32 = 0.215;
const REFERENCE_ASPECT: f32 = 45.0;
const STIFFNESS: f32 = 200_000.0;
const DAMPING: f32 = 1_500.0;
/// How the stiffness and the peak slip angle follow the sidewall's height.
const SIDEWALL_STIFFNESS: f32 = 0.3;
const SIDEWALL_PEAK: f32 = 0.35;
/// How the relaxation length follows the sidewall's height (a taller one flexes more).
const SIDEWALL_RELAXATION: f32 = 0.4;
/// Moment of inertia of what spins with the wheel on the hub (brake disc, hub, half the
/// drive shaft) per kg of the corner's unsprung mass without its wheel (m²).
pub const HUB_INERTIA: f32 = 0.004;
/// A bare rim rolling on the road (no tire on it) on its flange (`tire::RIM_FLANGE`): its
/// stiffness (N/m) and damping (N·s/m) against the road (steel or alloy on asphalt: very
/// stiff, no pressure in it), its friction (`RIM_GRIP`, μ ≈ 0.3, metal skidding on the
/// road, not the rubber's grip: picked, not measured), how much later than a tire its
/// grip peaks (a share of a tire's slip angle) and relaxes (of `RELAXATION`), and how much
/// harder it rolls than a tire (it scrapes and bites into the surface).
const RIM_STIFFNESS: f32 = 1_500_000.0;
const RIM_DAMPING: f32 = 3_000.0;
const RIM_PEAK: f32 = 0.3;
const RIM_RELAXATION: f32 = 0.2;
const RIM_ROLLING: f32 = 3.0;

/// The rim width that suits a tire best (inches per mm of tire width), and how far either
/// side of it a rim still takes the tire (inches).
const IDEAL_RIM: f32 = 0.8 / 25.4;
const RIM_SPREAD: f32 = 1.25;

/// The sizes there might be: rim diameters and widths (in tenths of an inch), tire widths (mm)
/// and sidewalls (% of the width).
pub const RIM_DIAMETERS: std::ops::RangeInclusive<u8> = 13..=20;
pub const RIM_WIDTHS: std::ops::RangeInclusive<u8> = 50..=120;
pub const RIM_WIDTH_STEP: usize = 5;
pub const TIRE_WIDTHS: std::ops::RangeInclusive<u16> = 145..=345;
pub const TIRE_WIDTH_STEP: usize = 10;
pub const ASPECTS: std::ops::RangeInclusive<u8> = 25..=75;
pub const ASPECT_STEP: usize = 5;

/// What a rim is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Material {
    /// Pressed out of sheet and welded.
    Steel,
    /// Cast aluminium.
    #[default]
    Cast,
    /// Forged aluminium: as strong with less of it.
    Forged,
}

impl Material {
    pub const ALL: [Material; 3] = [Material::Steel, Material::Cast, Material::Forged];

    pub fn name(self) -> &'static str {
        match self {
            Material::Steel => "Steel",
            Material::Cast => "Cast aluminium",
            Material::Forged => "Forged aluminium",
        }
    }

    /// What a rim of it weighs (kg): this much, and this much per inch of diameter times inch
    /// of width. (A cheap cast rim of an everyday size saves next to nothing over a pressed
    /// one; a forged one about a fifth.)
    fn mass(self) -> (f32, f32) {
        match self {
            Material::Steel | Material::Cast => (1.0, 0.068),
            Material::Forged => (0.8, 0.054),
        }
    }
}

/// A bolt pattern: how many studs, and the circle they're on (tenths of a mm). A centre lock's
/// is one nut, on no circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bolts {
    pub studs: u8,
    pub circle: u16,
}

impl Bolts {
    #[cfg(any(test, server))]
    const CENTRE_LOCK: &'static str = "centre-lock";

    /// As a file writes it (`4x100`, `5x114.3`, `centre-lock`).
    #[cfg(any(test, server))]
    pub fn parse(text: &str) -> Option<Bolts> {
        if text == Self::CENTRE_LOCK {
            return Some(Bolts {
                studs: 1,
                circle: 0,
            });
        }
        let (studs, circle) = text.split_once('x')?;
        let circle: f32 = circle.parse().ok()?;
        let made = Bolts {
            studs: studs.parse().ok()?,
            circle: (circle * 10.0).round() as u16,
        };
        ((3..=8).contains(&made.studs) && (800..=2500).contains(&made.circle)).then_some(made)
    }

    fn written(&self, times: &str) -> String {
        let (whole, tenth) = (self.circle / 10, self.circle % 10);
        match tenth {
            0 => format!("{}{times}{whole}", self.studs),
            _ => format!("{}{times}{whole}.{tenth}", self.studs),
        }
    }

    /// The interface a hub offers and its wheels name: `bolts.5x114.3`.
    #[cfg(any(test, server))]
    pub fn interface(&self) -> String {
        match self.circle {
            0 => format!("bolts.{}", Self::CENTRE_LOCK),
            _ => format!("bolts.{}", self.written("x")),
        }
    }

    /// For people: `5×114.3`.
    pub fn label(&self) -> String {
        match self.circle {
            0 => "centre lock".into(),
            _ => self.written("×"),
        }
    }
}

#[cfg(any(test, server))]
impl<'de> serde::Deserialize<'de> for Bolts {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Bolts::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "{text:?} is no bolt pattern (5x114.3, centre-lock)"
            ))
        })
    }
}

/// A rim: its diameter (inches) and width (tenths of an inch), its offset (`et`, mm: its middle
/// is this far inside of where it meets the hub), its bolt pattern and its bore (tenths of a mm).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rim {
    pub diameter: u8,
    pub width: u8,
    pub et: i16,
    pub bolts: Bolts,
    pub bore: u16,
}

impl Rim {
    /// Width (inches).
    pub fn width_inches(&self) -> f32 {
        f32::from(self.width) / 10.0
    }

    /// Radius of the bead seat, where the tire sits (m).
    pub fn radius(&self) -> f32 {
        f32::from(self.diameter) * INCH / 2.0
    }

    /// What one of `material` weighs, unless its file states it (`Catalogue::rim_mass`).
    pub fn mass(&self, material: Material) -> f32 {
        let (least, per_size) = material.mass();
        least + per_size * f32::from(self.diameter) * self.width_inches()
    }

    /// Moment of inertia about the axle (kg·m²) of one weighing `mass`.
    pub fn inertia(&self, mass: f32) -> f32 {
        RIM_INERTIA * mass * maths::powi(self.radius(), 2)
    }

    /// Why it doesn't bolt to a hub of `bolts` with a centre of `bore` (tenths of a mm), if it
    /// doesn't.
    pub fn misbolt(&self, bolts: Bolts, bore: u16) -> Option<String> {
        if self.bolts != bolts {
            return Some(format!(
                "the wheel is drilled {}, and the hub is {}",
                self.bolts.label(),
                bolts.label()
            ));
        }
        (self.bore < bore).then(|| {
            format!(
                "the wheel's {:.1} mm bore doesn't go over the hub's {:.1} mm centre",
                f32::from(self.bore) / 10.0,
                f32::from(bore) / 10.0
            )
        })
    }

    /// What it rolls on bare, without a tire (see `RIM_GRIP`): its flange's radius and
    /// its width, very stiff, slippery, its grip the same under any load, no pressure.
    /// `compound` is only for the heat (a rim has no tread to speak of).
    pub fn params(&self, compound: &Compound) -> TireParams {
        let width = self.width_inches() * INCH;
        TireParams {
            radius: self.radius() + RIM_FLANGE,
            width,
            stiffness: RIM_STIFFNESS,
            damping: RIM_DAMPING,
            compound: *compound,
            mu: RIM_GRIP,
            nominal_load: DESIGN_LOAD * width,
            load_sensitivity: 0.0,
            pneumatic_trail: 0.01,
            sidewall: RIM_PEAK,
            tread_area: width * std::f32::consts::TAU * self.radius(),
            rolling: ROLLING * RIM_ROLLING,
            relaxation: RELAXATION * RIM_RELAXATION,
            rim: 0.0,
            ..TireParams::of(*compound)
        }
    }

    /// Whether `tire` is a bare rim's (`params`: no tire's carcass is that stiff), for
    /// what's seen, heard and said of a corner (`CarSetup::corners`).
    pub fn is_bare(tire: &TireParams) -> bool {
        tire.stiffness == RIM_STIFFNESS
    }

    /// E.g. `16×7.0"`.
    pub fn label(&self) -> String {
        format!("{}×{:.1}\"", self.diameter, self.width_inches())
    }

    /// With all of what it's made in: `16×7.0 ET45 5×114.3`.
    pub fn fitment(&self) -> String {
        format!(
            "{}×{:.1} ET{} {}",
            self.diameter,
            self.width_inches(),
            self.et,
            self.bolts.label()
        )
    }

    /// One of the tests' own rims (`rim.alloy`, `rim.steel`), made in every size
    /// (`with_every_variant`): 4×100 studs, an offset of 45.
    #[cfg(any(test, server))]
    pub fn plain(diameter: u8, width: u8) -> Rim {
        Rim {
            diameter,
            width,
            et: 45,
            bolts: Bolts {
                studs: 4,
                circle: 1000,
            },
            bore: 731,
        }
    }

    /// Every size there might be, of `plain` rims (what's made is the catalogue's:
    /// `PartDef::rims`).
    #[cfg(any(test, server))]
    pub fn all() -> impl Iterator<Item = Rim> {
        RIM_DIAMETERS.flat_map(|diameter| {
            (RIM_WIDTHS.step_by(RIM_WIDTH_STEP)).map(move |width| Rim::plain(diameter, width))
        })
    }
}

/// What a tire is made for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Category {
    Economy,
    #[default]
    Touring,
    Performance,
    SemiSlick,
    Slick,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::Economy,
        Category::Touring,
        Category::Performance,
        Category::SemiSlick,
        Category::Slick,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Category::Economy => "Economy",
            Category::Touring => "Touring",
            Category::Performance => "Performance",
            Category::SemiSlick => "Semi-slick",
            Category::Slick => "Slick",
        }
    }
}

/// How a tire is built, against what its size makes it (1).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Construction {
    /// The sidewalls' stiffness: stiffer, it gives less under the car and answers sooner.
    pub stiffness: f32,
    pub weight: f32,
}

/// A tire's speed index: how fast it may be driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedIndex {
    S,
    T,
    H,
    V,
    W,
    Y,
    /// `(Y)`: past 300 km/h.
    Over,
}

impl SpeedIndex {
    pub const ALL: [SpeedIndex; 7] = [
        SpeedIndex::S,
        SpeedIndex::T,
        SpeedIndex::H,
        SpeedIndex::V,
        SpeedIndex::W,
        SpeedIndex::Y,
        SpeedIndex::Over,
    ];

    /// How it's written.
    pub fn label(self) -> &'static str {
        match self {
            SpeedIndex::S => "S",
            SpeedIndex::T => "T",
            SpeedIndex::H => "H",
            SpeedIndex::V => "V",
            SpeedIndex::W => "W",
            SpeedIndex::Y => "Y",
            SpeedIndex::Over => "(Y)",
        }
    }

    /// The speed it's good for (km/h). (`(Y)` only says more than 300: as fast as the fastest
    /// car here goes.)
    pub fn kmh(self) -> f32 {
        match self {
            SpeedIndex::S => 180.0,
            SpeedIndex::T => 190.0,
            SpeedIndex::H => 210.0,
            SpeedIndex::V => 240.0,
            SpeedIndex::W => 270.0,
            SpeedIndex::Y => 300.0,
            SpeedIndex::Over => 370.0,
        }
    }

    pub fn about(self) -> String {
        match self {
            SpeedIndex::Over => "over 300 km/h".into(),
            _ => format!("{:.0} km/h", self.kmh()),
        }
    }
}

#[cfg(any(test, server))]
impl<'de> serde::Deserialize<'de> for SpeedIndex {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        (SpeedIndex::ALL.into_iter())
            .find(|index| index.label() == text)
            .ok_or_else(|| {
                let all = SpeedIndex::ALL.map(SpeedIndex::label).join(", ");
                serde::de::Error::custom(format!("{text:?} is no speed index ({all})"))
            })
    }
}

/// What a tire of a size may be driven with: its load and speed indices (`91V`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rating {
    pub load: u8,
    pub speed: SpeedIndex,
}

/// The load indices there are, and what each carries (kg), from the first on.
pub const LOAD_INDICES: std::ops::RangeInclusive<u8> = 70..=116;
const CARRIES: [u16; 47] = [
    335, 345, 355, 365, 375, 387, 400, 412, 425, 437, 450, 462, 475, 487, 500, 515, 530, 545, 560,
    580, 600, 615, 630, 650, 670, 690, 710, 730, 750, 775, 800, 825, 850, 875, 900, 925, 950, 975,
    1000, 1030, 1060, 1090, 1120, 1150, 1180, 1215, 1250,
];

impl Rating {
    /// The load it carries (kg).
    pub fn carries(&self) -> f32 {
        let at = self.load.clamp(*LOAD_INDICES.start(), *LOAD_INDICES.end()) - LOAD_INDICES.start();
        f32::from(CARRIES[usize::from(at)])
    }

    /// How fast it may go (m/s) under `load` (kg): its index's speed, less when overloaded.
    pub fn limit(&self, load: f32) -> f32 {
        self.speed.kmh() / 3.6 * (self.carries() / load.max(1.0)).min(1.0)
    }

    /// `91V`.
    pub fn label(&self) -> String {
        format!("{}{}", self.load, self.speed.label())
    }
}

/// A tire's size: its width (mm), its sidewall's height (% of the width), and the rim
/// diameter it goes on (inches).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct TireSize {
    pub width: u16,
    pub aspect: u8,
    pub rim: u8,
}

impl TireSize {
    /// Width of the tread (m).
    pub fn width_m(&self) -> f32 {
        f32::from(self.width) / 1000.0
    }

    /// Height of the sidewall (m).
    pub fn sidewall(&self) -> f32 {
        self.width_m() * f32::from(self.aspect) / 100.0
    }

    /// Radius of the rim it sits on (m).
    pub fn rim_radius(&self) -> f32 {
        f32::from(self.rim) * INCH / 2.0
    }

    /// Outside radius, unloaded (m).
    pub fn radius(&self) -> f32 {
        self.rim_radius() + self.sidewall()
    }

    /// The load (N) it grips with its compound's friction at; more grips less per newton.
    pub fn design_load(&self) -> f32 {
        let diameter = 2.0 * self.radius();
        DESIGN_LOAD * self.width_m() * (diameter / DESIGN_DIAMETER).sqrt()
    }

    /// The tire of this size in `compound`.
    pub fn params(&self, compound: &Compound) -> TireParams {
        let wider = self.width_m() / REFERENCE_WIDTH;
        let taller = f32::from(self.aspect) / REFERENCE_ASPECT;
        let stiffer = wider.sqrt() * maths::powf(taller, -SIDEWALL_STIFFNESS);
        TireParams {
            radius: self.radius(),
            width: self.width_m(),
            stiffness: STIFFNESS * stiffer,
            damping: DAMPING * stiffer,
            compound: *compound,
            mu: GRIP * compound.grip,
            nominal_load: self.design_load(),
            sidewall: maths::powf(taller, SIDEWALL_PEAK),
            tread_area: self.areas().0,
            rolling: ROLLING * compound.rolling * wider.sqrt(),
            relaxation: RELAXATION * maths::powf(taller, SIDEWALL_RELAXATION),
            rim: self.rim_radius(),
            ..TireParams::of(*compound)
        }
    }

    /// `params`, built as `construction` says.
    pub fn built(&self, compound: &Compound, construction: Construction) -> TireParams {
        let made = self.params(compound);
        let stiffness = construction.stiffness;
        TireParams {
            stiffness: made.stiffness * stiffness,
            damping: made.damping * stiffness,
            // (As a lower sidewall does.)
            sidewall: made.sidewall / stiffness.sqrt(),
            relaxation: made.relaxation / stiffness.sqrt(),
            ..made
        }
    }

    /// Areas of the tread and of both sidewalls (m²).
    fn areas(&self) -> (f32, f32) {
        let (outside, inside) = (self.radius(), self.rim_radius());
        let tread = self.width_m() * std::f32::consts::TAU * outside;
        let sidewalls = std::f32::consts::TAU * (maths::powi(outside, 2) - maths::powi(inside, 2));
        (tread, sidewalls)
    }

    pub fn mass(&self) -> f32 {
        let (tread, sidewalls) = self.areas();
        TREAD_MASS * tread + SIDEWALL_MASS * sidewalls
    }

    /// Moment of inertia about the axle (kg·m²): the tread near the outside, the sidewalls
    /// as rings.
    pub fn inertia(&self) -> f32 {
        let (tread, sidewalls) = self.areas();
        let (outside, inside) = (self.radius(), self.rim_radius());
        TREAD_MASS * tread * maths::powi(TREAD_DEPTH * outside, 2)
            + SIDEWALL_MASS * sidewalls * (maths::powi(outside, 2) + maths::powi(inside, 2)) / 2.0
    }

    /// Whether it goes on `rim`: of its diameter, and not too narrow or wide for it.
    pub fn fits(&self, rim: &Rim) -> bool {
        let ideal = f32::from(self.width) * IDEAL_RIM;
        rim.diameter == self.rim && (rim.width_inches() - ideal).abs() <= RIM_SPREAD
    }

    /// E.g. `205/55 R16`.
    pub fn label(&self) -> String {
        format!("{}/{} R{}", self.width, self.aspect, self.rim)
    }

    /// The tire of `width` (mm) for rims of `rim` (inches) whose outside diameter is
    /// nearest `diameter` (m): the same rolling size on other rims or tires.
    pub fn nearest(width: u16, rim: u8, diameter: f32) -> TireSize {
        (ASPECTS.step_by(ASPECT_STEP))
            .map(|aspect| TireSize { width, aspect, rim })
            .min_by(|a, b| {
                let off = |tire: &TireSize| (2.0 * tire.radius() - diameter).abs();
                off(a).total_cmp(&off(b))
            })
            .expect("some sizes")
    }

    /// The width (tenths of an inch) of those of `rims` that suit this tire nearest `width`
    /// (`width` if none does).
    #[cfg(test)]
    pub fn rim_width_near(&self, width: u8, rims: &[Rim]) -> u8 {
        (rims.iter().filter(|rim| self.fits(rim)))
            .map(|rim| rim.width)
            .min_by_key(|w| w.abs_diff(width))
            .unwrap_or(width)
    }

    /// Every size there might be (what's made is the catalogue's: `PartDef::tires`).
    #[cfg(any(test, server))]
    pub fn all() -> impl Iterator<Item = TireSize> {
        RIM_DIAMETERS.flat_map(|rim| {
            (TIRE_WIDTHS.step_by(TIRE_WIDTH_STEP)).flat_map(move |width| {
                (ASPECTS.step_by(ASPECT_STEP)).map(move |aspect| TireSize { width, aspect, rim })
            })
        })
    }
}

/// An axle's wheels: rims of a design (in the catalogue's `designs`), and tires of a size and
/// a compound (in its `compounds`). What they weigh is the catalogue's (`Catalogue::wheel_mass`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wheel {
    pub rim: Rim,
    pub design: usize,
    pub tire: TireSize,
    pub compound: usize,
}

impl Wheel {
    /// The same wheel's rim a plain one of `diameter` and `width` with `tire` on it, of the
    /// tests' own design (`with_every_variant`).
    #[cfg(test)]
    pub fn plain(diameter: u8, width: u8, tire: TireSize, compound: usize) -> Self {
        let catalogue = crate::catalogue::with_every_variant();
        let design = (catalogue.designs.iter()).position(|design| design.id == "rim.alloy");
        Self {
            rim: Rim::plain(diameter, width),
            design: design.expect("the tests' rim"),
            tire,
            compound,
        }
    }
}

/// How far (m) a wheel on `rim` stands out of the knuckle's bearing on a hub whose face is
/// `face` (m) out of it: its middle, less than nothing inside of it.
pub fn out(face: f32, rim: &Rim) -> f32 {
    face - f32::from(rim.et) / 1000.0
}

/// The room in a wheel well: the largest tire (outside diameter, m, and width, mm), and the
/// smallest rim that clears the brakes (inches).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct WheelRoom {
    pub diameter: f32,
    pub width: u16,
    pub min_rim: u8,
}

impl WheelRoom {
    /// Why `wheel` doesn't go on here, if it doesn't.
    pub fn misfit(&self, wheel: &Wheel) -> Option<String> {
        let (rim, tire) = (&wheel.rim, &wheel.tire);
        if !tire.fits(rim) {
            Some(if tire.rim != rim.diameter {
                format!("{} tires need {}\" rims", tire.label(), tire.rim)
            } else {
                format!("{} tires don't suit {} rims", tire.label(), rim.label())
            })
        } else if rim.diameter < self.min_rim {
            Some(format!(
                "{}\" rims don't clear the brakes (at least {}\")",
                rim.diameter, self.min_rim
            ))
        } else if 2.0 * tire.radius() > self.diameter + 1e-4 {
            Some(format!(
                "{} tires are too tall for the wheel wells ({:.0} mm, room for {:.0})",
                tire.label(),
                2000.0 * tire.radius(),
                1000.0 * self.diameter
            ))
        } else if tire.width > self.width {
            Some(format!(
                "{} tires are too wide for the wheel wells (room for {} mm)",
                tire.label(),
                self.width
            ))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: u16, aspect: u8, rim: u8) -> TireSize {
        TireSize { width, aspect, rim }
    }

    #[test]
    fn sizes_weigh_what_real_ones_do() {
        let tire = size(205, 55, 16);
        assert!((tire.radius() - 0.316).abs() < 0.001);
        assert_eq!(tire.label(), "205/55 R16");
        // Tires from about 6.5 kg (a city car's) to 10.5 kg (a sports car's).
        assert!((size(165, 65, 14).mass() - 6.5).abs() < 0.3);
        assert!((tire.mass() - 8.8).abs() < 0.3);
        assert!((size(245, 40, 18).mass() - 10.5).abs() < 0.4);
        let rim = Rim::plain(16, 70);
        let mass = rim.mass(Material::Cast);
        assert!((mass - 8.6).abs() < 0.2);
        // Forged, it weighs about a fifth less.
        let forged = rim.mass(Material::Forged) / mass;
        assert!((0.75..0.85).contains(&forged), "{forged}");
        // A wheel and tire spins with about 1 kg·m².
        let inertia = rim.inertia(mass) + tire.inertia();
        assert!(inertia > 0.8 && inertia < 1.1, "{inertia}");
    }

    #[test]
    fn wider_tires_grip_more_but_roll_heavier() {
        let street = crate::physics::tire::rubber("street");
        let (narrow, wide) = (size(205, 45, 17), size(245, 40, 17));
        let (n, w) = (narrow.params(&street), wide.params(&street));
        // About 5 % more grip under the same load for a fifth more width.
        let more = w.friction(3500.0) / n.friction(3500.0);
        assert!(more > 1.04 && more < 1.07, "{more}");
        assert!(w.rolling > n.rolling && w.tread_area > n.tread_area);
        assert!(wide.mass() > narrow.mass() && wide.inertia() > narrow.inertia());
        // A lower sidewall is stiffer and peaks sooner.
        assert!(w.sidewall < n.sidewall && w.stiffness > n.stiffness);
    }

    #[test]
    fn tires_go_on_rims_of_their_size() {
        let tire = size(205, 55, 16);
        let rim = Rim::plain;
        assert!(tire.fits(&rim(16, 65)) && tire.fits(&rim(16, 75)));
        assert!(!tire.fits(&rim(17, 70)) && !tire.fits(&rim(16, 90)));
        let room = WheelRoom {
            diameter: 0.66,
            width: 225,
            min_rim: 15,
        };
        let wheel = |rim, tire| Wheel {
            rim,
            design: 0,
            tire,
            compound: 0,
        };
        assert_eq!(room.misfit(&wheel(rim(16, 70), tire)), None);
        assert!(room.misfit(&wheel(rim(17, 70), tire)).is_some());
        assert!(
            room.misfit(&wheel(rim(14, 60), size(205, 65, 14)))
                .is_some()
        );
        assert!(
            room.misfit(&wheel(rim(16, 70), size(205, 75, 16)))
                .is_some()
        );
        assert!(
            room.misfit(&wheel(rim(16, 80), size(245, 45, 16)))
                .is_some()
        );
        // On bigger rims, the tire that rolls the same size has a lower sidewall.
        let plus = TireSize::nearest(245, 18, 2.0 * size(225, 45, 17).radius());
        assert_eq!(plus, size(245, 35, 18));
        let rims: Vec<Rim> = Rim::all().collect();
        assert_eq!(plus.rim_width_near(70, &rims), 70);
        assert_eq!(plus.rim_width_near(55, &rims), 65);
    }

    /// A stiffer sidewall gives less and answers sooner; built as its size makes it, a tire's
    /// figures are its size's to the bit.
    #[test]
    fn construction_is_the_tires_own() {
        let street = crate::physics::tire::rubber("street");
        let tire = size(205, 55, 16);
        let built = |stiffness| {
            let weight = 1.0;
            tire.built(&street, Construction { stiffness, weight })
        };
        let (plain, stiff) = (built(1.0), built(1.2));
        assert_eq!(format!("{plain:?}"), format!("{:?}", tire.params(&street)));
        assert!(stiff.stiffness > plain.stiffness && stiff.damping > plain.damping);
        assert!(stiff.sidewall < plain.sidewall && stiff.relaxation < plain.relaxation);
        assert_eq!(stiff.mu, plain.mu);
        for (load, kg) in [
            (75, 387.0),
            (82, 475.0),
            (91, 615.0),
            (100, 800.0),
            (116, 1250.0),
        ] {
            let speed = SpeedIndex::V;
            assert_eq!(Rating { load, speed }.carries(), kg, "{load}");
        }
    }

    /// A rim goes on a hub of its own bolt pattern, over a centre no bigger than its bore.
    #[test]
    fn rims_bolt_to_hubs_of_their_pattern() {
        let bolts = |text| Bolts::parse(text).unwrap_or_else(|| panic!("{text}"));
        for (text, label) in [
            ("4x100", "4×100"),
            ("5x114.3", "5×114.3"),
            ("centre-lock", "centre lock"),
        ] {
            assert_eq!(bolts(text).label(), label);
            assert_eq!(bolts(text).interface(), format!("bolts.{text}"));
        }
        for text in ["", "5", "0x100", "5x9000", "5xwide"] {
            assert_eq!(Bolts::parse(text), None, "{text}");
        }
        let rim = Rim::plain(15, 60);
        assert_eq!(rim.misbolt(bolts("4x100"), 561), None);
        let why = rim.misbolt(bolts("5x114.3"), 561).unwrap();
        assert_eq!(why, "the wheel is drilled 4×100, and the hub is 5×114.3");
        let why = rim.misbolt(bolts("4x100"), 740).unwrap();
        assert!(
            why.contains("73.1 mm bore") && why.contains("74.0 mm"),
            "{why}"
        );
        assert_eq!(rim.fitment(), "15×6.0 ET45 4×100");
    }
}
