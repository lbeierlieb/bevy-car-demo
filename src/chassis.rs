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
use crate::catalogue::{Catalogue, Paint, Shared, Suspension};
use crate::physics::engine::parts::Parts;
use crate::physics::fuel::Tank;
use crate::wheels::{Wheel, WheelRoom};

/// Width a transverse engine's gearbox takes up at the end of its crank (m).
const TRANSAXLE_LENGTH: f32 = 0.36;
/// Room beside the engine with which the longest primaries fit, and the share of them
/// that fits with no room to spare.
const HEADER_SLACK: f32 = 0.3;
const HEADER_LEAST: f32 = 0.55;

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
    /// The longest exhaust primaries that fit, around an engine with room to spare (m).
    pub header_room: f32,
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
    /// It has a transfer output for a prop shaft to the rear axle (an all-wheel-drive
    /// transverse gearbox), and a slot for the centre coupling that splits the torque.
    pub transfer: bool,
    pub gears: Vec<f32>,
    pub reverse: f32,
    pub mass: f32,
    /// Most torque its stock clutch passes (N·m).
    pub clutch_torque: f32,
    /// Most torque its gears take for good (N·m at the input shaft): more wears them.
    pub torque: f32,
    /// Time the clutch stays open for a gear change, and takes to close again (s); an
    /// automatic's shift takes `shift_time`, with nothing to close again.
    pub shift_time: f32,
    pub engage_time: f32,
    /// Straight-cut dogs and no synchros: up a gear flat out on an ignition cut, down
    /// blipped, the clutch staying shut (see `Drivetrain::shift_to`).
    pub dogs: bool,
    /// An automatic: its torque converter (the clutch's torque then means nothing).
    pub automatic: Option<crate::physics::drivetrain::Automatic>,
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
/// The toe that can be set (degrees, toe-in positive), and the factory's front and rear.
pub const TOES: std::ops::RangeInclusive<f32> = -1.0..=1.0;
pub const FACTORY_TOE: [f32; 2] = [0.0, 0.25];
/// How far the front's caster can be set from the chassis' own with camber and caster
/// plates (degrees, more: leaning back further). Without plates it stays the chassis'.
pub const CASTERS: std::ops::RangeInclusive<f32> = -1.0..=3.0;
/// The clicks an adjustable damper's bump and rebound can be set to either way from its
/// valving as made (0), and the factor each click puts on that way's rate.
pub const CLICKS: std::ops::RangeInclusive<f32> = -6.0..=6.0;
pub const DAMPER_CLICK: f32 = 1.08;
/// How much stronger or weaker the brakes can be set than the factory's (a share of its
/// torque), and how far their balance can be moved from the factory's (a share of the
/// braking at the front).
pub const BRAKE_FORCES: std::ops::RangeInclusive<f32> = 0.7..=1.3;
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
    /// Ride frequency front and rear (Hz), and damping ratio.
    pub ride: [f32; 2],
    pub damping: f32,
    /// The factory's anti-roll bars, front and rear.
    pub bars: [RollBar; 2],
    /// The suspension kit `ride` and `damping` are for (in the catalogue's `suspensions`).
    pub suspension: usize,
    /// Static camber front and rear (degrees).
    pub camber: [f32; 2],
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
    /// The fuel tank.
    pub tank: Tank,
    pub bay: EngineBay,
    /// Where the mounts made for it put the middle of an engine's crankshaft, by the family's
    /// place in the catalogue's: m behind the front axle, right of the middle, over the ground
    /// (`geometry::engine::seat`).
    pub seats: Vec<(usize, [f32; 3])>,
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
    /// Longest exhaust primaries there's room for around the engine (m).
    pub header_room: f32,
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
        // The primaries run beside a longitudinal engine, and ahead of or behind a
        // transverse one.
        let slack = match bay.orientation {
            Orientation::Longitudinal => bay.width - across,
            Orientation::Transverse => bay.length - along,
        };
        let share = (HEADER_LEAST + (1.0 - HEADER_LEAST) * slack / HEADER_SLACK).min(1.0);
        Ok(Fit {
            swap: !catalogue
                .factory_families(self)
                .any(|offered| offered == family),
            header_room: (bay.header_room * share * 100.0).round() / 100.0,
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
    pub suspension: usize,
    /// The anti-roll bars front and rear.
    pub bars: [RollBar; 2],
    /// Front and rear.
    pub wheels: [Wheel; 2],
    /// Static camber (degrees) and cold tire pressure (bar), front and rear.
    pub camber: [f32; 2],
    pub pressure: [f32; 2],
    /// Toe-in (degrees), front and rear.
    pub toe: [f32; 2],
    /// The brakes' torque as a share of the factory's, and their balance moved this far
    /// to the front from the factory's (a share of the braking).
    pub brake_force: f32,
    pub brake_balance: f32,
    /// The ride height the springs' perches set, front and rear: mm over the design height
    /// (less than nothing: lower). The springs' knob, where they have one.
    pub ride_height: [f32; 2],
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
    /// How much further either way than the suspension kit's reach the front camber can
    /// be set (degrees): the camber and caster plates' (`Does::Plates`); none: no plates.
    pub plates: Option<f32>,
    /// Each axle's dampers' clicks, bump and rebound (within `CLICKS`): an adjustable
    /// damper's knobs (`Suspension::adjustable`); none: not adjustable.
    pub dampers: [Option<[f32; 2]>; 2],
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
            suspension: made.suspension,
            bars: made.bars,
            wheels: made.wheels,
            camber: made.camber,
            pressure: made.pressure,
            toe: FACTORY_TOE,
            brake_force: 1.0,
            brake_balance: 0.0,
            ride_height: [0.0; 2],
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

    /// The camber (degrees) the suspension kit is aligned to on `axle`.
    pub fn kit_camber(&self, axle: usize) -> f32 {
        self.chassis().camber[axle] - self.suspension().camber
    }

    /// The cambers (degrees) that can be set on `axle` with the suspension kit, at the
    /// front further with camber plates.
    pub fn camber_range(&self, axle: usize) -> std::ops::RangeInclusive<f32> {
        let plates = if axle == 0 {
            self.plates.unwrap_or(0.0)
        } else {
            0.0
        };
        let (kit, reach) = (self.kit_camber(axle), self.suspension().reach + plates);
        kit - reach..=kit + reach
    }

    /// How far the front's caster can be set from the chassis' (degrees): `CASTERS` with
    /// camber and caster plates, else not at all.
    pub fn caster_range(&self) -> std::ops::RangeInclusive<f32> {
        match self.plates {
            Some(_) => CASTERS,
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

    /// The suspension kit.
    pub fn suspension(&self) -> &Suspension {
        &self.catalogue.suspensions[self.suspension]
    }

    /// Fits the suspension kit `kit` (in the catalogue's `suspensions`), aligned as it
    /// comes.
    #[cfg(test)]
    pub fn set_suspension(&mut self, kit: usize) {
        self.suspension = kit;
        self.camber = [0, 1].map(|axle| self.kit_camber(axle));
    }

    /// The same car on the suspension kit `kit`.
    #[cfg(test)]
    pub fn with_suspension(mut self, kit: usize) -> Self {
        self.set_suspension(kit);
        self
    }

    /// Keeps the camber within what the suspension kit (and plates) can be set to, the
    /// caster within what the plates allow, the tire pressures within `PRESSURES`, and
    /// the toe and brakes within theirs.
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
            self.toe[axle] = self.toe[axle].clamp(*TOES.start(), *TOES.end());
        }
        (self.brake_force, self.brake_balance) = (
            (self.brake_force).clamp(*BRAKE_FORCES.start(), *BRAKE_FORCES.end()),
            (self.brake_balance).clamp(*BRAKE_BALANCES.start(), *BRAKE_BALANCES.end()),
        );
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

    /// `parts` as they sit in this car (with the room there is for their exhaust
    /// manifold), or why the engine doesn't fit.
    pub fn install(&self, mut parts: Parts) -> Result<Parts, Misfit> {
        parts.header_room = self
            .chassis()
            .fit_in(&self.catalogue, parts.family, self.bay())?
            .header_room;
        Ok(parts)
    }
}
