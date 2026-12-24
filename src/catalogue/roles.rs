//! The places a car has for parts, by the names the files give them (`Role`): a chassis'
//! file says which its shell has and what each offers, a panel's or a subframe's what goes
//! on it, a trim's which part is in each. Both sides of the car are one role (a factory car
//! has the same on either).

use serde::Deserialize;

use super::{DIVERTER, INTERCOOLER, RADIATOR};
use crate::items::{Gadget, Kind, Panel, Seat};
use crate::physics::exhaust::Stage;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Role {
    FrontBumper,
    /// On the front bumper (a formula car's front wing on its nose).
    FrontLip,
    Bonnet,
    Fenders,
    Doors,
    RearDoors,
    SideSkirts,
    /// The lid at the back, whatever it is: a hatch, a boot's, a rear engine's.
    Hatch,
    RearBumper,
    /// On the front doors, or on the shell of a car without any.
    Mirrors,
    /// On the lid, or on the shell: a spoiler or a wing.
    RearSpoiler,
    /// On the front bumper's corners.
    Canards,
    /// Bolted on a front fender's arch, and on the shell's rear ones.
    FrontFlare,
    BoltOnRearFlares,
    /// Under the rear bumper, or the shell's.
    Diffuser,
    DriverSeat,
    PassengerSeat,
    /// On a seat's bracket.
    SeatShell,
    RearBench,
    /// The corners' uprights: the steered ones, and what holds the rear hubs.
    FrontKnuckles,
    RearKnuckles,
    /// In the knuckles.
    FrontHubs,
    RearHubs,
    /// Of the wheels on the hubs.
    FrontRims,
    FrontTires,
    RearRims,
    RearTires,
    /// The brakes' calipers, or a drum's backing plates, on the knuckles.
    FrontCalipers,
    RearCalipers,
    /// Their discs, or drums, on the hubs.
    FrontDiscs,
    RearDiscs,
    /// The pads, or a drum's shoes, in the calipers.
    FrontPads,
    RearPads,
    MasterCylinder,
    BrakeBooster,
    /// What the brakes' balance is set with, where a car has it.
    BrakeValve,
    FrontBrakeDucts,
    RearBrakeDucts,
    FrontSprings,
    RearSprings,
    FrontDampers,
    RearDampers,
    FrontAntiRollBar,
    RearAntiRollBar,
    /// On the shell (inline, a transaxle), or on a transverse engine.
    Gearbox,
    /// The gearbox's own (all but an inline one have one in them).
    Differential,
    /// In a gearbox with a transfer output.
    CentreCoupling,
    /// Of a rear transaxle's car that drives the front wheels besides: with its differential in it.
    FrontAxleDrive,
    FrontDifferential,
    FrontDriveShafts,
    FrontSubframe,
    /// On the front subframe.
    EngineMounts,
    /// On the engine's flywheel.
    Clutch,
    RearSubframe,
    /// In the rear subframe, with its differential in it.
    RearAxleDrive,
    RearDifferential,
    RearDriveShafts,
    FloorTunnel,
    RearFlares,
    PropShaft,
    /// The exhaust's after the engine, front to back.
    FrontPipe,
    Catalyst,
    MiddlePipe,
    Silencer,
    Tailpipe,
    /// The intake's up to the throttle.
    AirFilter,
    InletPipe,
    HotPipe,
    ColdPipe,
    Radiator,
    /// On the radiator's back.
    RadiatorFans,
    Intercooler,
    DiverterValve,
    Ecu,
    TireSensors,
    TireGauge,
    LambdaGauge,
    KnockLight,
    Laptop,
    BoostGauge,
    EgtGauge,
    Horn,
    SoundDeadening,
    Bushings,
    /// The front's, which hold the struts' or springs' upper ends: rubber, or camber plates.
    TopMounts,
    InstrumentCluster,
    FuelTank,
    /// In the tank.
    FuelPump,
}

use Role::*;

/// The shell's places for the body and the seats, for the drive and the rest, in the order
/// of a car's slots (its corners' come between: `on_shell`).
const BODY: [Role; 14] = [
    FrontBumper,
    Bonnet,
    Fenders,
    Doors,
    RearDoors,
    SideSkirts,
    Hatch,
    RearBumper,
    Mirrors,
    RearSpoiler,
    Diffuser,
    DriverSeat,
    PassengerSeat,
    RearBench,
];
const REST: [Role; 42] = [
    FrontAntiRollBar,
    RearAntiRollBar,
    Gearbox,
    FrontAxleDrive,
    FrontDriveShafts,
    FrontSubframe,
    RearSubframe,
    FloorTunnel,
    RearFlares,
    PropShaft,
    FrontPipe,
    Catalyst,
    MiddlePipe,
    Silencer,
    Tailpipe,
    AirFilter,
    InletPipe,
    HotPipe,
    ColdPipe,
    Radiator,
    Intercooler,
    DiverterValve,
    Ecu,
    TireSensors,
    TireGauge,
    LambdaGauge,
    KnockLight,
    Laptop,
    BoostGauge,
    EgtGauge,
    Horn,
    SoundDeadening,
    Bushings,
    TopMounts,
    InstrumentCluster,
    MasterCylinder,
    BrakeBooster,
    BrakeValve,
    FrontBrakeDucts,
    RearBrakeDucts,
    FuelTank,
    BoltOnRearFlares,
];
/// An axle's corners' places.
const FRONT_CORNER: [Role; 3] = [FrontKnuckles, FrontSprings, FrontDampers];
const REAR_CORNER: [Role; 3] = [RearKnuckles, RearSprings, RearDampers];

/// What the simulation needs a place for on every shell (`items::corner_parts` counts them).
pub const EVERY_SHELL: [Role; 10] = [
    FrontKnuckles,
    RearKnuckles,
    FrontSprings,
    RearSprings,
    FrontDampers,
    RearDampers,
    FrontAntiRollBar,
    RearAntiRollBar,
    FrontSubframe,
    RearSubframe,
];

/// What goes on another part than the shell: on a panel, in a front or a rear subframe.
pub const ON_A_PANEL: &[Role] = &[
    FrontLip,
    Canards,
    Mirrors,
    RearSpoiler,
    Diffuser,
    FrontFlare,
];
pub const IN_FRONT_SUBFRAME: &[Role] = &[EngineMounts];
pub const IN_REAR_SUBFRAME: &[Role] = &[RearAxleDrive, RearDriveShafts];

/// Every place a shell can have, in the order of a car's slots: the role, and which of its
/// slots (`Role::names`). Each corner's are together, in `items::CORNERS`' order.
pub fn on_shell() -> Vec<(Role, usize)> {
    let each = |roles: &'static [Role]| {
        (roles.iter()).flat_map(|&role| (0..role.names().len()).map(move |n| (role, n)))
    };
    let corner = |roles: &'static [Role], side| roles.iter().map(move |&role| (role, side));
    each(&BODY)
        .chain(corner(&FRONT_CORNER, 0))
        .chain(corner(&FRONT_CORNER, 1))
        .chain(corner(&REAR_CORNER, 0))
        .chain(corner(&REAR_CORNER, 1))
        .chain(each(&REST))
        .collect()
}

impl Role {
    /// The kind of part that goes there.
    pub fn kind(self) -> Kind {
        self.about().0
    }

    /// What its slots are called, for people (and in saved cars), where a file says no other
    /// name: one, a pair's left and right one, or each corner's.
    pub fn names(self) -> &'static [&'static str] {
        self.about().1
    }

    /// What it's called on a part that has one of a pair (a door's mirror).
    pub fn single(self) -> &'static str {
        match self {
            Mirrors => "Mirror",
            _ => self.names()[0],
        }
    }

    /// Whether a new car must have something there (`SlotDef::required`), where a file
    /// doesn't say.
    pub fn required(self) -> bool {
        self.about().2
    }

    fn about(self) -> (Kind, &'static [&'static str], bool) {
        match self {
            FrontBumper => (Kind::Body(Panel::FrontBumper), &["Front bumper"], false),
            FrontLip => (Kind::Body(Panel::FrontLip), &["Front lip"], false),
            Bonnet => (Kind::Body(Panel::Bonnet), &["Bonnet"], false),
            Fenders => (
                Kind::Body(Panel::Fender),
                &["Left fender", "Right fender"],
                false,
            ),
            Doors => (Kind::Body(Panel::Door), &["Left door", "Right door"], false),
            RearDoors => (
                Kind::Body(Panel::RearDoor),
                &["Left rear door", "Right rear door"],
                false,
            ),
            SideSkirts => (
                Kind::Body(Panel::SideSkirt),
                &["Left side skirt", "Right side skirt"],
                false,
            ),
            Hatch => (Kind::Body(Panel::Hatch), &["Hatch"], false),
            RearBumper => (Kind::Body(Panel::RearBumper), &["Rear bumper"], false),
            Mirrors => (
                Kind::Body(Panel::Mirror),
                &["Left mirror", "Right mirror"],
                false,
            ),
            RearSpoiler => (Kind::Body(Panel::RearSpoiler), &["Rear spoiler"], false),
            Diffuser => (Kind::Body(Panel::Diffuser), &["Diffuser"], false),
            Canards => (Kind::Body(Panel::Canards), &["Canards"], false),
            FrontFlare => (Kind::Body(Panel::Flare), &["Arch flare"], false),
            BoltOnRearFlares => (
                Kind::Body(Panel::Flare),
                &["Left rear arch flare", "Right rear arch flare"],
                false,
            ),
            DriverSeat => (Kind::Seat(Seat::Front), &["Driver's seat"], true),
            PassengerSeat => (Kind::Seat(Seat::Front), &["Passenger seat"], false),
            SeatShell => (Kind::Seat(Seat::Shell), &["Seat"], true),
            RearBench => (Kind::Seat(Seat::RearBench), &["Rear bench"], false),
            FrontKnuckles => (
                Kind::Knuckle,
                &[
                    "Steering knuckle, front left",
                    "Steering knuckle, front right",
                ],
                true,
            ),
            RearKnuckles => (
                Kind::Knuckle,
                &["Hub carrier, rear left", "Hub carrier, rear right"],
                true,
            ),
            FrontHubs | RearHubs => (Kind::Hub, &["Hub"], true),
            FrontRims | RearRims => (Kind::Rim, &["Rim"], true),
            FrontTires | RearTires => (Kind::Tire, &["Tire"], true),
            FrontCalipers | RearCalipers => (Kind::Caliper, &["Brake caliper"], true),
            FrontDiscs | RearDiscs => (Kind::Disc, &["Brake disc"], true),
            FrontPads | RearPads => (Kind::Pads, &["Brake pads"], true),
            MasterCylinder => (Kind::MasterCylinder, &["Brake master cylinder"], true),
            BrakeBooster => (Kind::Booster, &["Brake booster"], true),
            BrakeValve => (Kind::BrakeValve, &["Brake balance valve"], false),
            FrontBrakeDucts => (Kind::BrakeDucts, &["Front brake ducts"], false),
            RearBrakeDucts => (Kind::BrakeDucts, &["Rear brake ducts"], false),
            FrontSprings => (
                Kind::Spring,
                &["Spring, front left", "Spring, front right"],
                true,
            ),
            RearSprings => (
                Kind::Spring,
                &["Spring, rear left", "Spring, rear right"],
                true,
            ),
            FrontDampers => (
                Kind::Damper,
                &["Damper, front left", "Damper, front right"],
                true,
            ),
            RearDampers => (
                Kind::Damper,
                &["Damper, rear left", "Damper, rear right"],
                true,
            ),
            FrontAntiRollBar => (Kind::AntiRollBar, &["Front anti-roll bar"], true),
            RearAntiRollBar => (Kind::AntiRollBar, &["Rear anti-roll bar"], true),
            Gearbox => (Kind::Gearbox, &["Gearbox"], true),
            Differential => (Kind::Differential, &["Differential"], true),
            CentreCoupling => (Kind::Centre, &["Centre coupling"], false),
            FrontAxleDrive => (Kind::AxleDrive, &["Front axle drive"], false),
            FrontDifferential => (Kind::Differential, &["Front differential"], true),
            FrontDriveShafts => (Kind::DriveShafts, &["Front drive shafts"], true),
            FrontSubframe => (Kind::FrontSubframe, &["Front subframe"], true),
            EngineMounts => (Kind::EngineMounts, &["Engine mounts"], false),
            Clutch => (Kind::Clutch, &["Clutch"], true),
            RearSubframe => (Kind::RearSubframe, &["Rear subframe"], true),
            RearAxleDrive => (Kind::AxleDrive, &["Rear axle drive"], false),
            RearDifferential => (Kind::Differential, &["Rear differential"], true),
            RearDriveShafts => (Kind::DriveShafts, &["Rear drive shafts"], false),
            FloorTunnel => (Kind::Tunnel, &["Floor tunnel"], false),
            RearFlares => (Kind::Flares, &["Rear flares"], false),
            PropShaft => (Kind::PropShaft, &["Prop shaft"], false),
            FrontPipe => (Kind::Piping(Stage::Front), &["Front pipe"], false),
            Catalyst => (Kind::Piping(Stage::Catalyst), &["Catalyst"], false),
            MiddlePipe => (Kind::Piping(Stage::Middle), &["Middle pipe"], false),
            Silencer => (Kind::Piping(Stage::Silencer), &["Silencer"], false),
            Tailpipe => (Kind::Piping(Stage::Tail), &["Tailpipe"], false),
            AirFilter => (Kind::Piping(Stage::Filter), &["Air filter"], false),
            InletPipe => (Kind::Piping(Stage::Inlet), &["Inlet pipe"], false),
            HotPipe => (Kind::Piping(Stage::Hot), &["Hot charge pipe"], false),
            ColdPipe => (Kind::Piping(Stage::Cold), &["Cold charge pipe"], false),
            Radiator => (Kind::EnginePart(RADIATOR), &["Radiator"], true),
            RadiatorFans => (Kind::Fans, &["Radiator fans"], false),
            Intercooler => (Kind::EnginePart(INTERCOOLER), &["Intercooler"], true),
            DiverterValve => (Kind::EnginePart(DIVERTER), &["Diverter valve"], true),
            Ecu => (Kind::Ecu, &["ECU"], true),
            FuelTank => (Kind::FuelTank, &["Fuel tank"], true),
            FuelPump => (Kind::FuelPump, &["Fuel pump"], true),
            TireSensors => (
                Kind::Gadget(Gadget::TireSensor),
                &[
                    "Tire temperature sensor, front left",
                    "Tire temperature sensor, front right",
                    "Tire temperature sensor, rear left",
                    "Tire temperature sensor, rear right",
                ],
                false,
            ),
            TireGauge => (
                Kind::Gadget(Gadget::TireGauge),
                &["Tire temperature gauge"],
                false,
            ),
            LambdaGauge => (Kind::Gadget(Gadget::LambdaGauge), &["Lambda gauge"], false),
            KnockLight => (Kind::Gadget(Gadget::KnockLight), &["Knock light"], false),
            Laptop => (Kind::Gadget(Gadget::Laptop), &["Laptop"], false),
            BoostGauge => (Kind::Gadget(Gadget::BoostGauge), &["Boost gauge"], false),
            EgtGauge => (Kind::Gadget(Gadget::EgtGauge), &["EGT gauge"], false),
            Horn => (Kind::Horn, &["Horn"], true),
            SoundDeadening => (Kind::Deadening, &["Sound deadening"], true),
            Bushings => (Kind::Bushings, &["Suspension bushings"], true),
            TopMounts => (Kind::TopMounts, &["Front top mounts"], true),
            InstrumentCluster => (Kind::Cluster, &["Instrument cluster"], true),
        }
    }

    /// The role of the `n`th slot of `kind` on a part of the kind `on`, `front` saying which
    /// axle it's at (a hub's, a brake's, a rim's, a tire's, an axle drive's); none: the engine's, or a wheel's own
    /// (its rim and tire have theirs).
    pub fn of(on: Kind, kind: Kind, n: usize, front: bool) -> Option<Role> {
        let axle = |front: Role, rear: Role, n: usize| Some([front, rear][(n / 2).min(1)]);
        match kind {
            Kind::Wheel => None,
            Kind::Knuckle => axle(FrontKnuckles, RearKnuckles, n),
            Kind::Hub => Some(if front { FrontHubs } else { RearHubs }),
            Kind::Rim => Some(if front { FrontRims } else { RearRims }),
            Kind::Tire => Some(if front { FrontTires } else { RearTires }),
            Kind::Caliper => Some(if front { FrontCalipers } else { RearCalipers }),
            Kind::Disc => Some(if front { FrontDiscs } else { RearDiscs }),
            Kind::Pads => Some(if front { FrontPads } else { RearPads }),
            Kind::Spring => axle(FrontSprings, RearSprings, n),
            Kind::Damper => axle(FrontDampers, RearDampers, n),
            Kind::AntiRollBar => Some([FrontAntiRollBar, RearAntiRollBar][n.min(1)]),
            Kind::BrakeDucts => Some([FrontBrakeDucts, RearBrakeDucts][n.min(1)]),
            Kind::Body(Panel::Flare) => Some(match on {
                Kind::Body(_) => FrontFlare,
                _ => BoltOnRearFlares,
            }),
            Kind::Seat(Seat::Front) => Some([DriverSeat, PassengerSeat][n.min(1)]),
            Kind::Differential => Some(match on {
                Kind::AxleDrive if front => FrontDifferential,
                Kind::AxleDrive => RearDifferential,
                _ => Differential,
            }),
            Kind::AxleDrive => Some(match on {
                Kind::RearSubframe => RearAxleDrive,
                _ => FrontAxleDrive,
            }),
            Kind::DriveShafts => Some(match on {
                Kind::RearSubframe => RearDriveShafts,
                _ => FrontDriveShafts,
            }),
            // The rest have a role each.
            _ => (BODY.iter().chain(&REST))
                .chain(&[
                    FrontLip,
                    Canards,
                    SeatShell,
                    EngineMounts,
                    Clutch,
                    CentreCoupling,
                    RadiatorFans,
                    FuelPump,
                ])
                .copied()
                .find(|role| role.kind() == kind),
        }
    }
}
