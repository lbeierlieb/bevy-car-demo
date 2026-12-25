//! The cars there are, without their engines: each chassis has an engine bay, a body,
//! suspension, wheels and brakes, and a list of the engines the factory offers in it.
//! Engines, gearboxes and the rest are independent of the chassis: a car is built from a
//! chassis and whatever fits it (`CarBuild`, and the engine's `Parts`).
//!
//! What fits: an engine goes into any bay it has the space for, the only hard limit of
//! the chassis. An engine the factory never offered there needs a swap subframe, and the
//! room around the engine limits how long the exhaust manifold's primaries can be. The
//! gearbox bolts to engines of its bellhousing pattern (`Catalogue::bolts`).

use crate::maths;
use bevy::prelude::*;

use crate::body::{Body, Wheels};
use crate::catalogue::{Catalogue, Paint, Shared};
use crate::physics::cooling::Layout;
use crate::physics::drivetrain::{Automatic, Coupler};
use crate::physics::engine::parts::Parts;
use crate::physics::fuel::Tank;
use crate::wheels::{Wheel, WheelRoom};

/// Width a transverse engine's gearbox takes up at the end of its crank (m).
const TRANSAXLE_LENGTH: f32 = 0.36;

/// Where the engine sits and which way its crank points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Orientation {
    /// Across the car, the gearbox on the end of the crank beside it.
    Transverse,
    Longitudinal,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct EngineBay {
    pub place: String,
    pub orientation: Orientation,
    /// The space there is: along the car, across it, and up (m).
    pub length: f32,
    pub width: f32,
    pub height: f32,
    /// Where the engine's and the gearbox's centres are, behind the front axle (m).
    pub engine_at: f32,
    pub gearbox_at: f32,
}

/// How a gearbox is built, which is what a chassis needs of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum GearboxKind {
    /// Beside a transverse engine, with the differential in it.
    Transverse,
    /// Behind a longitudinal engine at the front, a shaft to the driven axle.
    Inline,
    /// At the driven axle of a mid- or rear-engined car, with the differential in it.
    Transaxle,
}

impl GearboxKind {
    /// What it's called, for people and mounts: "transverse".
    pub fn name(self) -> &'static str {
        match self {
            GearboxKind::Transverse => "transverse",
            GearboxKind::Inline => "inline",
            GearboxKind::Transaxle => "transaxle",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gearbox {
    /// Its part's (`gearbox.5-speed-transverse`).
    pub id: String,
    pub name: String,
    pub kind: GearboxKind,
    /// The engines' bellhousing pattern it bolts to (`Family::bellhousing`, see
    /// `Catalogue::bolts`).
    pub bellhousing: String,
    /// What has to be on the engine for it: a clutch, a converter or a dual clutch, with the
    /// splines of its input shaft, no wider than its bellhousing has room for (mm).
    pub shifts: Shifts,
    pub splines: String,
    pub clutch_room: f32,
    pub gears: Vec<f32>,
    pub reverse: f32,
    /// Its final drive's ratio (none in an inline one: the axle drive has it).
    pub final_drive: Option<f32>,
    /// Without its differential (kg).
    pub mass: f32,
    /// The splines of the drive shafts that go into it (none into an inline one), and the flange
    /// of the prop shaft it turns: an inline one's output, or a transfer output, with a slot for
    /// the centre coupling that splits the torque.
    pub drive_shafts: Option<String>,
    pub prop_shaft: Option<String>,
    pub case: Case,
    /// Most torque its gears take for good (N·m at the input shaft): more wears them.
    pub torque: f32,
    /// Time the clutch stays open for a gear change, and takes to close again (s); an
    /// automatic's shift takes `shift_time`, with nothing to close again.
    pub shift_time: f32,
    pub engage_time: f32,
    /// Straight-cut dogs and no synchros: up a gear flat out on an ignition cut, down
    /// blipped, the clutch staying shut (see `Drivetrain::shift_to`).
    pub dogs: bool,
}

/// A gearbox's case (mm; `geometry::engine::gearbox`): its bellhousing, long and across, and how far
/// all of it goes from the engine's face. Where the middle of its differential is, and the flange its
/// prop shaft goes on: away from the engine, up from the crankshaft's axis, and across from it (behind
/// a transverse one: less than nothing).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Case {
    pub bell: [f32; 2],
    pub long: f32,
    #[cfg_attr(any(test, server), serde(default))]
    pub axle: Option<[f32; 3]>,
    #[cfg_attr(any(test, server), serde(default))]
    pub prop: Option<[f32; 3]>,
}

impl Case {
    pub fn fine(&self) -> bool {
        let [long, across] = self.bell;
        (50.0..=400.0).contains(&long)
            && (150.0..=500.0).contains(&across)
            && (long..=1200.0).contains(&self.long)
            && ([self.axle, self.prop].iter().flatten().flatten()).all(|mm| mm.abs() <= 1500.0)
    }
}

/// Where a shell has its radiator and intercoolers, and what it lets the air in by itself. A place
/// is where the middle of a core's foot is: behind the front axle, above the ground, left of the
/// middle (m).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct CoolingPlaces {
    /// The shell's own openings (free areas, m²): to the radiator, and to a side-mount intercooler.
    /// 0: its front bumper has them (`items::Aero::openings`).
    pub openings: [f32; 2],
    pub radiator: [f32; 3],
    /// How far forward the radiator leans (degrees).
    #[cfg_attr(any(test, server), serde(default))]
    pub leans: f32,
    /// The radiator support it stands in: how wide and how high it's open, and how far ahead of the
    /// radiator's middle the crash bar is, which is what an intercooler has in front of it (m).
    /// None: the radiators stand somewhere of their own, with no place ahead of them.
    #[cfg_attr(any(test, server), serde(default))]
    pub support: Option<[f32; 3]>,
    /// A top-mount intercooler's place over the engine (its core lies flat), and a side-mount one's.
    #[cfg_attr(any(test, server), serde(default))]
    pub top: Option<[f32; 3]>,
    #[cfg_attr(any(test, server), serde(default))]
    pub side: Option<[f32; 3]>,
    /// How far a side-mount intercooler's top leans in, towards the car's middle (degrees).
    #[cfg_attr(any(test, server), serde(default))]
    pub side_leans: f32,
}

impl CoolingPlaces {
    pub fn fine(&self) -> bool {
        self.openings.iter().all(|x| (0.0..=2.0).contains(x))
            && (-80.0..=80.0).contains(&self.leans)
            && (0.0..=80.0).contains(&self.side_leans)
            && (self.support.iter().flatten()).all(|x| (0.0..=3.0).contains(x))
    }

    /// Whether an intercooler of `layout` has a place.
    pub fn takes(&self, layout: Layout) -> bool {
        match layout {
            Layout::Front => self.support.is_some(),
            Layout::Top => self.top.is_some(),
            Layout::Side => self.side.is_some(),
        }
    }
}

/// How a gearbox is shifted, and so what turns its input (`drivetrain::Coupler`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Shifts {
    /// By the driver, with a clutch.
    #[default]
    Clutch,
    /// By itself, behind a torque converter.
    Converter,
    /// By itself, with two clutches.
    DualClutch,
}

impl Shifts {
    pub const ALL: [Shifts; 3] = [Shifts::Clutch, Shifts::Converter, Shifts::DualClutch];

    /// What it takes on the engine, for people.
    pub fn takes(self) -> &'static str {
        match self {
            Shifts::Clutch => "clutch",
            Shifts::Converter => "torque converter",
            Shifts::DualClutch => "dual clutch",
        }
    }

    pub fn of(coupler: &Coupler) -> Self {
        match coupler {
            Coupler::Plates { .. } => Shifts::Clutch,
            Coupler::Converter { .. } => Shifts::Converter,
            Coupler::Packs { .. } => Shifts::DualClutch,
        }
    }
}

impl Gearbox {
    /// Whether it turns a prop shaft besides its own axle's drive shafts (all-wheel drive).
    pub fn transfer(&self) -> bool {
        self.kind != GearboxKind::Inline && self.prop_shaft.is_some()
    }

    /// The torque converter (or a dual-clutch gearbox's standing for one) with `coupler` on the
    /// engine, if it's an automatic; one without its converter has a plain one's figures, and turns
    /// nothing (`items::driveline`).
    pub fn automatic(&self, coupler: &Coupler) -> Option<Automatic> {
        let plain = |dual_clutch| Automatic {
            capacity: 1.0,
            stall_ratio: 1.0,
            coupling: 1.0,
            lockup: 0.0,
            dual_clutch,
        };
        match (self.shifts, *coupler) {
            (Shifts::Clutch, _) => None,
            (Shifts::DualClutch, _) => Some(plain(true)),
            (
                Shifts::Converter,
                Coupler::Converter {
                    capacity,
                    stall_ratio,
                    coupling,
                    lockup,
                },
            ) => Some(Automatic {
                capacity,
                stall_ratio,
                coupling,
                lockup,
                dual_clutch: false,
            }),
            (Shifts::Converter, _) => Some(Automatic {
                capacity: 120.0,
                ..plain(false)
            }),
        }
    }
}

/// Whether a chassis' floor has a tunnel for a prop shaft to the rear axle: from the
/// factory, once a floor tunnel is welded in (a part, at a chassis shop), or never.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Tunnel {
    Never,
    Kit,
    Factory,
}

impl Tunnel {
    pub const ALL: [Tunnel; 3] = [Tunnel::Never, Tunnel::Kit, Tunnel::Factory];
}

/// The cold tire pressures that can be set (bar).
pub const PRESSURES: std::ops::RangeInclusive<f32> = 1.2..=3.5;
/// The factory's toe front and rear (degrees, toe-in positive).
pub const FACTORY_TOE: [f32; 2] = [0.0, 0.25];
/// The clicks an adjustable damper's bump and rebound can be set to either way from its
/// valving as made (0), and the factor each click puts on that way's rate.
pub const CLICKS: std::ops::RangeInclusive<f32> = -6.0..=6.0;
pub const DAMPER_CLICK: f32 = 1.08;
/// How far a proportioning valve moves the brakes' balance from what their parts make it (a share
/// of the braking at the front).
pub const BRAKE_BALANCES: std::ops::RangeInclusive<f32> = -0.1..=0.1;

#[derive(Clone, Debug, PartialEq)]
pub struct Chassis {
    pub name: String,
    pub class: String,
    pub about: String,
    /// Where the brakes' booster (or, without a place for one, the master cylinder) bolts to the
    /// shell, pointing ahead: behind the front axle, above the ground, left of the middle (m).
    pub brakes_at: [f32; 3],
    /// The bare shell's sprung mass (kg): without engine, gearbox, seats and every part
    /// hung on it (subframes, engine mounts, shafts, body panels, springs, dampers, bars,
    /// the exhaust, cooling, the ECU: they carry their own, see `car::hung_masses`). Its
    /// centre behind the front axle (m), and the height of the whole car's centre of mass
    /// (m).
    pub mass: f32,
    pub mass_at: f32,
    pub cg_height: f32,
    pub wheelbase: f32,
    /// Front and rear: track on the factory's hubs and wheels (m), the factory's rims and
    /// tires, the room in the wheel wells, and what the arms and shafts add to the unsprung
    /// mass of a corner's wheel, brake, hub and knuckle (kg).
    pub track: [f32; 2],
    pub wheels: [Wheel; 2],
    pub room: [WheelRoom; 2],
    pub arms: [f32; 2],
    /// How far out of its knuckle's bearing a factory wheel stands on its factory hub, front
    /// and rear (m; `wheels::out`): `track` is with that, another rim's or hub's moves it
    /// (`items::track`).
    pub offset: [f32; 2],
    /// The factory's anti-roll bars, front and rear.
    pub bars: [RollBar; 2],
    /// Static camber front and rear (degrees) as its base trim leaves the factory, and what its
    /// arms' own adjusters can set it to, and each wheel's toe (degrees, toe-in positive): least
    /// and most.
    pub camber: [f32; 2],
    pub cambers: [[f32; 2]; 2],
    pub toes: [[f32; 2]; 2],
    /// The front steering axes' caster (degrees, leaning back): see
    /// `ArmGeometry::caster`.
    pub caster: f32,
    /// The side view of the front and the rear suspension (wishbones and struts; see
    /// `ArmGeometry::side_swing`): the angle of the line from the patch to the side view's
    /// instant centre (degrees, rising towards the car's middle: anti-dive at the front,
    /// anti-lift at the rear) and how far along the car the centre is from the axle (m;
    /// the drive's anti-squat or anti-lift goes by the line from the hub, lower by the
    /// wheel's radius over this).
    pub side_angle: [f32; 2],
    pub side_arm: [f32; 2],
    /// Bump steer front and rear (wishbones and struts; see `ArmGeometry::toe_gain`): toe-in
    /// per metre of travel (degrees/m; toe-out: less than nothing).
    pub bump_toe: [f32; 2],
    /// The rubber bushings' give front and rear, any linkage (see `ArmGeometry::give`;
    /// other bushings a factor on all of it, `items::bushing_give`):
    /// compliance steer, toe-in per kN of the tire's force towards the car's middle
    /// (degrees/kN; toe-out: less than nothing; at the front toe-out steers the car out of
    /// a bend, at the rear toe-in); compliance camber (degrees/kN of it, the top going out); recession, how far the
    /// upright moves back per kN of the tire's force backwards (mm/kN, braking and
    /// impacts), and the toe-in that comes with it (degrees/kN).
    pub compliance_steer: [f32; 2],
    pub compliance_camber: [f32; 2],
    pub recession: [f32; 2],
    pub recession_steer: [f32; 2],
    /// Cold tire pressures front and rear (bar): what suits the factory tires under the
    /// car's weight (see `TireParams::suited_pressure`).
    pub pressure: [f32; 2],
    /// Front wheels' angle at full lock (radians): the steering's own angle, a bicycle's
    /// front wheel's on the axle's middle (each wheel's is that with the Ackermann's split).
    /// This and the Ackermann are the factory's front knuckles' (the base trim's), standing in
    /// on a car without any (`items::steering`).
    pub max_steer: f32,
    /// The steering's Ackermann (per cent; see
    /// `steering::wheel_steer`): 100 both front wheels' axes meet on the rear axle's line,
    /// the inside wheel of a turn steered more; 0 parallel; less than nothing the outside
    /// wheel steered more.
    pub ackermann: f32,
    /// Steering wheel rotation lock to lock (degrees): full lock at either end. A wheel
    /// base is set to it, or held in it by the soft lock (`wheel_base`).
    pub wheel_range: f32,
    pub drag_area: f32,
    pub downforce_area: [f32; 2],
    pub cooling: CoolingPlaces,
    /// Where outside air gets to by its engine, for an intake's mouth.
    pub fresh: Vec<crate::physics::intake::Fresh>,
    /// The fuel tank.
    pub tank: Tank,
    pub bay: EngineBay,
    /// Where the mounts made for it put the middle of an engine's crankshaft, by the family's
    /// place in the catalogue's: m behind the front axle, right of the middle, over the ground
    /// (`geometry::engine::seat`).
    pub seats: Vec<(usize, [f32; 3])>,
    /// Where its gearbox's mount bolts on: on the front subframe (a transverse engine's), on a
    /// crossmember in the tunnel (one along the car's), on the rear subframe (a transaxle's): behind
    /// the front axle, right of the middle, above the ground (m).
    pub gearbox_mount: [f32; 3],
    /// Whether its floor has room for a prop shaft to the rear axle (see `Tunnel`).
    pub tunnel: Tunnel,
    /// The factory's gearbox and clutch (in the catalogue's `gearboxes` and `clutches`), and
    /// final drive.
    pub gearbox: usize,
    pub clutch: usize,
    pub final_drive: f32,
    /// Codes of the engines the factory offers, the base one first.
    pub engines: Vec<String>,
    /// The one paint (in the catalogue's `paints`, a dull factory one) it leaves the
    /// factory in.
    pub paint: usize,
    pub body: Body,
    /// The driver's eyes: behind the nose, above the ground, and left of the centreline.
    pub eye: [f32; 3],
    /// How well the cabin keeps out sound, 0 (stripped out, or no roof) to 1 (a quiet
    /// saloon): a share of what comes through the body.
    pub insulation: f32,
    /// How often it turns up in traffic, relative to the others.
    pub traffic: f32,
    /// Where it carries loose parts (see `cargo`).
    pub hold: crate::cargo::Hold,
}

/// A solid anti-roll bar. Those made for an axle all sit on the same links, so a bar's
/// roll stiffness goes with its diameter to the fourth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollBar {
    /// Its diameter (mm; 0: none at all).
    pub diameter: u8,
    /// The roll stiffness a 20 mm bar gives the axle (N·m per degree of body roll).
    pub rate: f32,
    /// Where it runs.
    pub run: BarRun,
}

/// Where an axle's anti-roll bar runs across the car: how far behind the axle its straight is (less
/// than nothing: ahead) and how high over the ground, and how far out from the middle it bends to
/// the levers its links hold (m).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct BarRun {
    pub back: f32,
    pub up: f32,
    pub reach: f32,
}

impl RollBar {
    /// The roll stiffness it gives the axle (N·m per degree).
    pub fn stiffness(&self) -> f32 {
        self.rate * maths::powi(f32::from(self.diameter) / 20.0, 4)
    }

    /// Its diameter and stiffness, for people.
    pub fn label(&self) -> String {
        if self.diameter == 0 {
            // (A chassis made without one has "none" among its sizes.)
            return "None".into();
        }
        format!("{} mm ({:.0} N·m/°)", self.diameter, self.stiffness())
    }
}

/// Why an engine doesn't go into a bay.
#[derive(Clone, Debug, PartialEq)]
pub struct Misfit(pub String);

/// How an engine sits in a chassis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// The factory never offered the engine's family here: it needs a swap subframe.
    pub swap: bool,
}

impl Chassis {
    pub fn wheels(&self) -> Wheels {
        Wheels {
            wheelbase: self.wheelbase,
            track: self.track,
            radius: self.wheels.map(|wheel| wheel.tire.radius()),
            width: self.wheels.map(|wheel| wheel.tire.width_m()),
        }
    }

    /// How an engine of `family` (in `catalogue`'s `families`) fits in its own bay (at
    /// the front), or why it doesn't: it needs the space, and nothing else.
    pub fn fit(&self, catalogue: &Catalogue, family: usize) -> Result<Fit, Misfit> {
        self.fit_in(catalogue, family, &self.bay)
    }

    /// How an engine of `family` fits in `bay` (the chassis' own, or an engine subframe's),
    /// or why it doesn't.
    pub fn fit_in(
        &self,
        catalogue: &Catalogue,
        family: usize,
        bay: &EngineBay,
    ) -> Result<Fit, Misfit> {
        let engine = &catalogue.families[family];
        // Across the car, the gearbox sits on the end of the crank.
        let (along, across) = match bay.orientation {
            Orientation::Longitudinal => (engine.length, engine.width),
            Orientation::Transverse => (engine.width, engine.length + TRANSAXLE_LENGTH),
        };
        let short = [
            (along - bay.length, "long"),
            (across - bay.width, "wide"),
            (engine.height - bay.height, "tall"),
        ];
        let over: Vec<String> = short
            .iter()
            .filter(|(by, _)| *by > 1e-4)
            .map(|(by, way)| format!("{:.0} cm too {way}", (by * 100.0 - 0.05).ceil().max(1.0)))
            .collect();
        if !over.is_empty() {
            return Err(Misfit(format!(
                "{} for the {} bay",
                over.join(", "),
                bay.place
            )));
        }
        Ok(Fit {
            swap: !catalogue
                .factory_families(self)
                .any(|offered| offered == family),
        })
    }
}

/// A car as built, apart from its engine (which is its `Parts`): the chassis and what's
/// fitted to it, each by its place in its catalogue.
#[derive(Clone, Debug, PartialEq)]
pub struct CarBuild {
    /// What everything's in.
    pub catalogue: Shared,
    pub chassis: usize,
    pub paint: usize,
    pub gearbox: usize,
    pub clutch: usize,
    pub final_drive: f32,
    /// The anti-roll bars front and rear.
    pub bars: [RollBar; 2],
    /// Front and rear.
    pub wheels: [Wheel; 2],
    /// Static camber (degrees) and cold tire pressure (bar), front and rear.
    pub camber: [f32; 2],
    pub pressure: [f32; 2],
    /// Toe-in (degrees), front and rear.
    pub toe: [f32; 2],
    /// How far the brakes' balance is moved to the front from what their parts make it (a share of
    /// the braking): the knob of the proportioning valve; none without one, which can't be set.
    pub brake_balance: Option<f32>,
    /// How far the coilovers' perches are turned up from where they're delivered, front and rear
    /// (mm; less than nothing: down): the threaded dampers' knob, none on any other.
    pub perches: [Option<f32>; 2],
    /// The rear wing's angle (degrees), if there's a wing: its knob.
    pub wing: f32,
    /// The engine subframe the engine and gearbox sit in (in the catalogue's `defs`), if
    /// they aren't in the chassis' own bay (see `bay`).
    pub rear_bay: Option<usize>,
    /// How much sound deadening the shell has (`Does::Deadening`'s share; 0 without any):
    /// with less the cabin keeps out less sound (`audio::paths::CabinShape`).
    pub deadening: f32,
    /// The front's caster moved from the chassis' own (degrees, within `caster_range`):
    /// the camber and caster plates' knob, none without them.
    pub caster: f32,
    /// The camber and caster plates in place of the front's rubber top mounts; none: no plates.
    pub plates: Option<Plates>,
    /// Each axle's dampers' clicks, bump and rebound (within `CLICKS`): an adjustable
    /// damper's knobs (`springs::Damper::clicks`); none: not adjustable.
    pub dampers: [Option<[f32; 2]>; 2],
}

/// What camber and caster plates let the front's top mounts be set to besides what the chassis' own
/// adjusters do: how much further in and out the camber goes (degrees), and the caster from the
/// chassis' own, least and most (degrees; more: leaning back further).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Plates {
    pub further_in: f32,
    pub further_out: f32,
    pub caster: [f32; 2],
}

impl CarBuild {
    /// The chassis as it leaves the factory (of the built-in catalogue).
    #[cfg(test)]
    pub fn factory(chassis: usize) -> Self {
        Self::factory_in(&crate::catalogue::builtin(), chassis)
    }

    /// `catalogue`'s `chassis` as it leaves the factory.
    pub fn factory_in(catalogue: &Shared, chassis: usize) -> Self {
        let made = &catalogue.chassis[chassis];
        Self {
            catalogue: catalogue.clone(),
            chassis,
            paint: made.paint,
            gearbox: made.gearbox,
            clutch: made.clutch,
            final_drive: made.final_drive,
            bars: made.bars,
            wheels: made.wheels,
            camber: made.camber,
            pressure: made.pressure,
            toe: FACTORY_TOE,
            brake_balance: None,
            perches: [None; 2],
            wing: 0.0,
            rear_bay: None,
            deadening: 1.0,
            caster: 0.0,
            plates: None,
            dampers: [None; 2],
        }
    }

    /// The bay the engine and gearbox sit in: an engine subframe's (`rear_bay`), else the
    /// chassis' own.
    pub fn bay(&self) -> &EngineBay {
        let def = self.rear_bay.and_then(|d| self.catalogue.defs.get(d));
        match def.map(|def| &def.does) {
            Some(crate::items::Does::EngineSubframe(bay)) => bay,
            _ => &self.chassis().bay,
        }
    }

    /// The cambers (degrees) that can be set on `axle`: what the chassis' own adjusters do, at the
    /// front further with camber plates.
    pub fn camber_range(&self, axle: usize) -> std::ops::RangeInclusive<f32> {
        let [low, high] = self.chassis().cambers[axle];
        match self.plates.filter(|_| axle == 0) {
            Some(plates) => low - plates.further_in..=high + plates.further_out,
            None => low..=high,
        }
    }

    /// The toe (degrees) that can be set on `axle`: what the chassis' own adjusters do.
    pub fn toe_range(&self, axle: usize) -> std::ops::RangeInclusive<f32> {
        let [low, high] = self.chassis().toes[axle];
        low..=high
    }

    /// How far the front's caster can be set from the chassis' (degrees): as camber and caster
    /// plates let it, else not at all.
    pub fn caster_range(&self) -> std::ops::RangeInclusive<f32> {
        match self.plates {
            Some(Plates { caster, .. }) => caster[0]..=caster[1],
            None => 0.0..=0.0,
        }
    }

    /// The clicks `axle`'s dampers can be set to: `CLICKS` if they're adjustable, else
    /// none.
    pub fn click_range(&self, axle: usize) -> std::ops::RangeInclusive<f32> {
        match self.dampers[axle] {
            Some(_) => CLICKS,
            None => 0.0..=0.0,
        }
    }

    /// Keeps the camber and the toe within what the chassis (and plates) can be set to, the
    /// caster within what the plates allow, the tire pressures within `PRESSURES`, and
    /// the brakes within theirs.
    pub fn clamp_alignment(&mut self) {
        let casters = self.caster_range();
        self.caster = self.caster.clamp(*casters.start(), *casters.end());
        for axle in 0..2 {
            if let Some(clicks) = &mut self.dampers[axle] {
                for click in clicks {
                    *click = click.clamp(*CLICKS.start(), *CLICKS.end());
                }
            }
            let range = self.camber_range(axle);
            self.camber[axle] = self.camber[axle].clamp(*range.start(), *range.end());
            let pressure = self.pressure[axle];
            self.pressure[axle] = pressure.clamp(*PRESSURES.start(), *PRESSURES.end());
            let toes = self.toe_range(axle);
            self.toe[axle] = self.toe[axle].clamp(*toes.start(), *toes.end());
        }
        if let Some(balance) = &mut self.brake_balance {
            *balance = balance.clamp(*BRAKE_BALANCES.start(), *BRAKE_BALANCES.end());
        }
    }

    pub fn chassis(&self) -> &Chassis {
        &self.catalogue.chassis[self.chassis]
    }

    /// The same car on tires of `compound` (in the catalogue's `compounds`) all round.
    #[cfg(test)]
    pub fn on_compound(mut self, compound: usize) -> Self {
        for wheel in &mut self.wheels {
            wheel.compound = compound;
        }
        self
    }

    pub fn gearbox(&self) -> &Gearbox {
        &self.catalogue.gearboxes[self.gearbox]
    }

    /// The tire compound's rubber on `axle`.
    pub fn rubber(&self, axle: usize) -> &crate::physics::tire::Compound {
        &self.catalogue.compounds[self.wheels[axle].compound].rubber
    }

    /// The paint (in the catalogue's `paints`).
    pub fn paint(&self) -> &Paint {
        &self.catalogue.paints[self.paint]
    }

    pub fn color(&self) -> Color {
        let [r, g, b] = self.paint().color;
        Color::srgb(r, g, b)
    }

    /// E.g. `205/55 R16 street on 16×7.0"`, the wheels on `axle`.
    pub fn wheel_label(&self, axle: usize) -> String {
        self.catalogue.wheel_label(&self.wheels[axle])
    }

    /// The factory's engine `option` for the chassis (the base one if there's no such),
    /// fitted to it.
    pub fn factory_engine(&self, option: usize) -> Parts {
        let engines = &self.chassis().engines;
        let code = engines.get(option).unwrap_or(&engines[0]);
        let parts = Parts::factory_in(&self.catalogue, code).expect("a factory engine");
        self.install(parts).expect("factory engines fit")
    }

    /// `parts` as they sit in this car, or why the engine doesn't fit.
    pub fn install(&self, parts: Parts) -> Result<Parts, Misfit> {
        let chassis = self.chassis();
        chassis.fit_in(&self.catalogue, parts.family, self.bay())?;
        Ok(parts)
    }
}
