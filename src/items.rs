//! Cars as parts: every part there is has a definition in the catalogue (`PartDef`, with
//! a stable string id), and a car is a tree of `Item`s, owned pieces of those definitions:
//! the chassis with a part in each of its slots, some parts with slots of their own (an
//! engine has a long block and bolt-ons, a wheel a rim and a tire, a gearbox a differential). A stock car is a `Trim`: such a tree as the factory builds it.
//!
//! The simulation still builds a car from a `CarBuild` and the engine's `Parts`:
//! `Item::resolve` works those out of a car's tree, and `assemble` puts a `CarBuild` and
//! `Parts` back into a tree (keeping what they don't say, such as each body part's
//! paint), for the shops that still change cars that way. Where a tree says more than a
//! `CarBuild` can (another spring on the right than on the left), the left one counts.

use crate::body::addons::{Addon, Sheet};
use crate::catalogue::{
    Catalogue, Clutch, DIRECT_INJECTORS, EGT_PROBE, EcuDef, HIGH_PRESSURE_PUMP, INJECTORS,
    INTERCOOLER, RADIATOR, THROTTLE_BODY,
};
use crate::chassis::{
    BRAKE_BALANCES, CarBuild, EngineBay, Gearbox, GearboxKind, Misfit, PRESSURES, RollBar, Shifts,
};
use crate::physics::brakes::{Caliper, Disc, Pads};
use crate::physics::cooling::{
    BARE_NOSE, Cooler, Fans, InCar, Layout, OPENING_DRAG, Openings, Radiator,
};
use crate::physics::drivetrain::{Differential, Drive, PROP_SHAFT, REAR_SHAFTS, SHAFTS, Slip};
use crate::physics::engine::carburettor::Carburettor;
use crate::physics::engine::ecu::Injection;
use crate::physics::engine::hardware::Manifold;
use crate::physics::engine::parts::{Effect, Fitted, Header, Parts};
use crate::physics::exhaust::{Boss, Piping, Stage};
use crate::physics::fuel::{Pump, Tank};
use crate::physics::tubes::Shape;
use crate::physics::{shafts, springs};
use crate::wheels::{Bolts, Rating, Rim, TireSize, Wheel};

/// Body panels, each painted, all optional (a missing one only changes the
/// drag, `Panel::missing_drag`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Panel {
    FrontBumper,
    FrontLip,
    Bonnet,
    Fender,
    Door,
    Mirror,
    SideSkirt,
    Hatch,
    RearSpoiler,
    RearBumper,
    Diffuser,
    /// A four-door's rear doors (behind the front ones; only a four-door's model has them).
    RearDoor,
    /// Plates on the front bumper's corners, the pair.
    Canards,
    /// A flare bolted onto the edge of a wheel arch: a front one on its fender, a rear one on the
    /// shell.
    Flare,
}

impl Panel {
    pub const ALL: [Panel; 14] = [
        Panel::FrontBumper,
        Panel::FrontLip,
        Panel::Bonnet,
        Panel::Fender,
        Panel::Door,
        Panel::Mirror,
        Panel::SideSkirt,
        Panel::Hatch,
        Panel::RearSpoiler,
        Panel::RearBumper,
        Panel::Diffuser,
        Panel::RearDoor,
        Panel::Canards,
        Panel::Flare,
    ];
}

/// Seats: the driver's (a slot that must have one) and the passenger's are front seats. A shell goes
/// in any car on a bracket made for it, which is the front seat there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Seat {
    Front,
    RearBench,
    Shell,
}

impl Seat {
    pub const ALL: [Seat; 3] = [Seat::Front, Seat::RearBench, Seat::Shell];
}

/// The kinds of horn (`Does::Horn`): how each sounds is `audio::horns`'.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Horn {
    /// One disc horn, bright.
    Single,
    /// Two discs a third apart: the usual car horn.
    Dual,
    /// Two trumpets, lower and fuller.
    LowDual,
    /// An electro-mechanical vibrator horn: raspy, rising as it starts.
    Classic,
    /// Three trumpets on a compressor: loud, a chord.
    Air,
}

impl Horn {
    pub const ALL: [Horn; 5] = [
        Horn::Single,
        Horn::Dual,
        Horn::LowDual,
        Horn::Classic,
        Horn::Air,
    ];

    /// A short name, for files and logs.
    #[cfg(test)]
    pub fn slug(self) -> &'static str {
        match self {
            Horn::Single => "single",
            Horn::Dual => "dual",
            Horn::LowDual => "low-dual",
            Horn::Classic => "classic",
            Horn::Air => "air",
        }
    }

    /// What it sounds like, for the parts list.
    pub fn about(self) -> &'static str {
        match self {
            Horn::Single => "One bright tone",
            Horn::Dual => "Two tones, the usual car horn",
            Horn::LowDual => "Two low tones, full and deep",
            Horn::Classic => "A raspy old-time honk",
            Horn::Air => "Three trumpets, very loud",
        }
    }

    /// The horn fitted to `car` (in the shell's own "Horn" slot), if any.
    pub fn of(catalogue: &Catalogue, car: &Item) -> Option<Horn> {
        let def = catalogue.defs.get(car.def)?;
        (def.slots.iter().zip(&car.slots))
            .filter(|(slot, _)| slot.kind == Kind::Horn)
            .find_map(|(_, item)| match item.as_ref()?.def(catalogue).does {
                Does::Horn(horn) => Some(horn),
                _ => None,
            })
    }
}

/// Instruments and electronics in the car, which the game shows but the simulation doesn't
/// know: tire temperature sensors (one a corner, infrared, on the body), gauges on the
/// dashboard (each showing what its sensor reads), and the tuning laptop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Gadget {
    TireSensor,
    TireGauge,
    LambdaGauge,
    KnockLight,
    Laptop,
    BoostGauge,
    EgtGauge,
}

impl Gadget {
    pub const ALL: [Gadget; 7] = [
        Gadget::TireSensor,
        Gadget::TireGauge,
        Gadget::LambdaGauge,
        Gadget::KnockLight,
        Gadget::Laptop,
        Gadget::BoostGauge,
        Gadget::EgtGauge,
    ];
}

/// What of the gadgets a car has (`Gadgets::of`): the HUD's gauges and the laptop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gadgets {
    /// A tire temperature sensor at each corner (`CORNERS`' order).
    pub tire_sensors: [bool; 4],
    pub tire_gauge: bool,
    pub lambda_gauge: bool,
    pub knock_light: bool,
    pub boost_gauge: bool,
    pub egt_gauge: bool,
    pub laptop: bool,
}

impl Gadgets {
    /// The gadgets fitted to `car` (in the chassis' own slots).
    pub fn of(catalogue: &Catalogue, car: &Item) -> Self {
        let mut gadgets = Self::default();
        let Some(def) = catalogue.defs.get(car.def) else {
            return gadgets;
        };
        let mut sensors = 0;
        for (slot, item) in def.slots.iter().zip(&car.slots) {
            let Kind::Gadget(gadget) = slot.kind else {
                continue;
            };
            let fitted = item.is_some();
            match gadget {
                Gadget::TireSensor => {
                    if let Some(corner) = gadgets.tire_sensors.get_mut(sensors) {
                        *corner = fitted;
                    }
                    sensors += 1;
                }
                Gadget::TireGauge => gadgets.tire_gauge |= fitted,
                Gadget::LambdaGauge => gadgets.lambda_gauge |= fitted,
                Gadget::KnockLight => gadgets.knock_light |= fitted,
                Gadget::Laptop => gadgets.laptop |= fitted,
                Gadget::BoostGauge => gadgets.boost_gauge |= fitted,
                Gadget::EgtGauge => gadgets.egt_gauge |= fitted,
            }
        }
        gadgets
    }
}

/// What kind of slot a part goes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A car's shell, the root of its tree.
    Chassis,
    Body(Panel),
    Seat(Seat),
    /// A rim with a tire on it.
    Wheel,
    Rim,
    Tire,
    /// A brake's caliper, or a drum's backing plate with its wheel cylinder: on a knuckle.
    Caliper,
    /// A brake disc, or a drum: on a hub, under the wheel.
    Disc,
    /// A caliper's pads, or a drum's shoes, the pair.
    Pads,
    /// The brakes' master cylinder and booster, on the shell.
    MasterCylinder,
    Booster,
    /// What sets how much of the braking is the front's: a proportioning valve in the lines, or a
    /// race car's balance bar on the pedal (its knob).
    BrakeValve,
    /// Ducts blowing outside air on an axle's brakes, the pair.
    BrakeDucts,
    /// A radiator's electric fans, on its back.
    Fans,
    /// The fuel tank, and the pump in it.
    FuelTank,
    FuelPump,
    Spring,
    Damper,
    AntiRollBar,
    Gearbox,
    /// The ring gear and the pinion in a housing of their own, at an axle whose gearbox is
    /// elsewhere, with a slot for the differential.
    AxleDrive,
    /// In a gearbox (a transverse one, a transaxle) or an axle drive.
    Differential,
    /// A clutch, or what an automatic or a dual-clutch gearbox has in its place: on the engine's
    /// flywheel.
    Clutch,
    Ecu,
    /// An engine: the block with what's inside it (the engine shop's work), its cylinder
    /// head, and what's bolted onto them (intake, exhaust manifold, flywheel…).
    LongBlock,
    /// A cylinder head with its valves and cams, made for an engine family; in a long
    /// block, the engine shop's work.
    Head,
    /// One of the catalogue's engine slots (`Catalogue::slots`, by its place).
    EnginePart(usize),
    /// An exhaust manifold, made for an engine family: it decides how the exhaust is
    /// gathered, and carries the turbos (if it has mounts for them).
    Manifold,
    /// A turbo, on one of a manifold's mounts.
    Turbo,
    /// The frame the rear suspension hangs on: plain, or with a mount for an axle drive
    /// (then with slots for it and the rear drive shafts).
    RearSubframe,
    /// The shaft from a gearbox's output (inline) or transfer output (all-wheel drive) to
    /// the rear axle drive (a rear transaxle's to the front one), along the floor's tunnel.
    PropShaft,
    /// A part of the exhaust after the engine, made for its chassis, at its place along it.
    Piping(Stage),
    /// A pair of drive shafts: from the gearbox's differential to the front wheels (in the
    /// car, on a chassis whose gearbox sits across it), or from the rear axle drive (or a
    /// transaxle) to the rear wheels (in a rear subframe's slot).
    DriveShafts,
    /// The centre coupling of an all-wheel-drive gearbox, splitting the torque between
    /// the axles.
    Centre,
    /// A floor tunnel: welded in, it makes room in the floor for a prop shaft.
    Tunnel,
    /// The frame at the front axle: the front suspension and (on most cars) the engine
    /// mounts hang on it.
    FrontSubframe,
    /// Engine mounts: made for a subframe's mounting points on one side and an engine
    /// family's on the other, they carry the engine.
    EngineMounts,
    /// Flares welded onto the rear quarters: room in the rear arches for wider wheels.
    Flares,
    /// A corner's upright, made for its chassis (the hub turns in it, the brake's caliper bolts
    /// to it): a front one is a steering knuckle, whose steering arm sets how far the wheel
    /// turns; a rear one, called a hub carrier, doesn't steer.
    Knuckle,
    /// A hub in a knuckle: the wheel bolts to it, the drive shaft goes into it.
    Hub,
    /// An instrument or electronics in the car (see `Gadget`).
    Gadget(Gadget),
    /// The horn (every road car has a slot for one: see `Horn`).
    Horn,
    /// Sound deadening: the mats and foam lining a road car's shell, made for its chassis.
    /// Without it the cabin lets more of the engine and the road in (`CarBuild::deadening`).
    Deadening,
    /// The suspension's bushings, the whole set (the arms' pivots, front and rear): how
    /// much the uprights give under the tires' force (`bushing_give`).
    Bushings,
    /// The front's top mounts, the pair, which hold the struts' or the springs' upper ends to the
    /// body: rubber, or camber and caster plates.
    TopMounts,
    /// The instrument cluster: the rev counter, the speedometer and the indicator arrows,
    /// in the dashboard's standard slot (any cluster fits any car; see `cluster`).
    Cluster,
}

/// What a part does, as far as the game's code knows kinds of parts.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    /// The catalogue's chassis (by its place).
    Chassis(usize),
    /// Only there (its mass counts): a rear bench, a gadget.
    Nothing,
    /// A body panel, and what it does to the air.
    Body(Aero),
    /// A wheel: holds a rim and a tire.
    Wheel,
    /// A rim of the catalogue's design (by its place in `designs`), in the fitments its
    /// variants are.
    Rim(usize),
    /// A tire of the catalogue's compound (by its place), in the sizes its variants are.
    Tire(usize),
    Caliper(crate::physics::brakes::Caliper),
    Disc(crate::physics::brakes::Disc),
    Pads(crate::physics::brakes::Pads),
    MasterCylinder(crate::physics::brakes::Master),
    Booster(crate::physics::brakes::Booster),
    /// A proportioning valve or a balance bar: its knob is the balance (`CarBuild::brake_balance`).
    BrakeValve,
    /// Brake ducts, and how much more of the air driving moves past the discs they blow on them (a
    /// share).
    BrakeDucts(f32),
    Fans(Fans),
    FuelTank(Tank),
    FuelPump(Pump),
    /// A spring, how it's made (how stiff and how long is its size's: `Size::Spring`), and whether
    /// it's a coilover's, made for no car (`Damper::misfit`).
    Spring {
        made: springs::Spring,
        coilover: bool,
    },
    /// A damper (how stiff is its size's: `Size::Damper`).
    Damper(springs::Damper),
    /// An anti-roll bar of the front (0) or rear (1) axle, in the diameters its variants
    /// are, and the roll stiffness a 20 mm one gives (`RollBar::rate`), and where it runs.
    AntiRollBar {
        axle: usize,
        rate: f32,
        run: crate::chassis::BarRun,
    },
    /// The catalogue's gearbox (by its place).
    Gearbox(usize),
    AxleDrive(shafts::AxleDrive),
    Differential(Slip),
    /// The catalogue's clutch (by its place).
    Clutch(usize),
    /// The catalogue's ECU (by its place in `ecus`).
    Ecu(usize),
    /// A version of an engine family (both by their places in the catalogue).
    Block {
        family: usize,
        version: usize,
    },
    /// The cylinder head `head` of an engine family (both by their places in the
    /// catalogue: `Family::heads`).
    Head {
        family: usize,
        head: usize,
    },
    /// Part `part` of the catalogue's engine slot `slot`.
    EnginePart {
        slot: usize,
        part: usize,
    },
    /// The exhaust manifold `manifold` of an engine family (both by their places in the
    /// catalogue: `Family::manifolds`).
    Manifold {
        family: usize,
        manifold: usize,
    },
    /// A rear subframe, with a mount for an axle drive or not.
    RearSubframe {
        mount: bool,
        /// The linkage its arms make.
        linkage: crate::physics::suspension::Linkage,
        /// How much wider than the chassis' its pickup points make the track (m; see
        /// `track`).
        wider: f32,
    },
    PropShaft(shafts::PropShaft),
    Piping(Piping),
    /// A pipe made for one car (`physics::tubes`): what it does is its item's own shape's.
    MadePipe,
    /// A header made for one car, on the engine family's (by its place) exhaust ports.
    MadeHeader {
        family: usize,
    },
    DriveShafts(shafts::DriveShafts),
    /// A centre coupling: the share of the torque it sends to the axle its gearbox drives
    /// (`front`: the front axle, or a rear transaxle's rear one), and how it moves torque
    /// from the faster axle to the slower one (a reactive coupling sends everything to
    /// that axle and only moves torque once its wheels spin faster).
    Centre {
        front: f32,
        coupling: Differential,
    },
    /// Room in the floor for a prop shaft (it provides `TUNNEL`).
    Tunnel,
    /// A rear subframe with an engine bay ahead of the rear axle (behind the seats): it
    /// carries an engine and a transverse gearbox driving the rear wheels through its
    /// drive shafts, in slots of its own (see `powertrain`).
    EngineSubframe(crate::chassis::EngineBay),
    /// A front subframe: the linkage its arms make, and how much wider than the chassis'
    /// its pickup points make the track (m; see `track`).
    FrontSubframe {
        linkage: crate::physics::suspension::Linkage,
        wider: f32,
    },
    /// Engine mounts for the engine family `family` (by its place).
    EngineMounts {
        family: usize,
    },
    /// Arches with more room (widebody fenders, rear flares): this much more width for
    /// the tires (mm).
    Arch {
        wider: u16,
    },
    /// A corner's upright, and how it steers (none: a rear hub carrier). Both front corners
    /// take the same kind (`knuckle_misfit`).
    Knuckle(Option<Steers>),
    /// A hub.
    Hub(Hub),
    /// A horn of its kind.
    Horn(Horn),
    /// Sound deadening, as much of the shell's full lining as it is (a share: 1 the full
    /// one, less a light one; `CarBuild::deadening`).
    Deadening(f32),
    /// The suspension's bushings: a factor on all the chassis' compliance (its rubber
    /// ones' 1; stiffer ones less: see `Chassis::compliance_steer`).
    Bushings(f32),
    /// A front seat, a bracket for one or the seat on it: how it holds its driver.
    Seat(crate::adjust::Chair),
    /// The front's top mounts: camber and caster plates (`CarBuild::plates`), whose knob is the
    /// caster from the chassis' (`CarBuild::caster`); none: rubber, which sets nothing.
    TopMounts(Option<crate::chassis::Plates>),
    /// An instrument cluster: its scales and look.
    Cluster(crate::cluster::Cluster),
}

/// How a front knuckle steers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steers {
    /// The steering's own angle at full lock (radians; `CarSetup::max_steer`): a shorter
    /// steering arm turns the wheel further for the same rack travel.
    pub lock: f32,
    /// The Ackermann (per cent; `Chassis::ackermann`): the steering arm's angle.
    pub ackermann: f32,
}

/// What a wheel bolts to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hub {
    pub bolts: Bolts,
    /// The diameter of its centre, which the wheel's bore goes over (tenths of a mm).
    pub bore: u16,
    /// How far its face, where the wheel sits, is out of the middle of its bearing in the
    /// knuckle (m).
    pub face: f32,
}

/// The factor on the chassis' compliance a car's bushings give (1 without any: what's
/// missing keeps the factory's figures).
pub fn bushing_give(catalogue: &Catalogue, car: &Item) -> f32 {
    match car.fitted(catalogue, Kind::Bushings).next() {
        Some(bushings) => match bushings.def(catalogue).does {
            Does::Bushings(give) => give,
            _ => 1.0,
        },
        None => 1.0,
    }
}

/// How `car`'s front knuckles steer (the left one's; none without any: what's missing keeps the
/// factory's figures).
pub fn steering(catalogue: &Catalogue, car: &Item) -> Option<Steers> {
    let corners = corner_parts(catalogue, car);
    let knuckle = corners[..2].iter().find_map(|corner| corner.knuckle)?;
    match knuckle.def(catalogue).does {
        Does::Knuckle(steers) => steers,
        _ => None,
    }
}

/// The parts at one of a car's corners (see `corner_parts`), each if fitted.
#[derive(Clone, Copy, Debug, Default)]
pub struct CornerParts<'a> {
    /// The upright, the hub in it, and the wheel and the brake's disc (or drum) on that; the
    /// caliper (or a drum's backing plate) on the upright, the pads in it. Without one, those on it
    /// aren't there either.
    pub knuckle: Option<&'a Item>,
    pub hub: Option<&'a Item>,
    pub wheel: Option<&'a Item>,
    pub disc: Option<&'a Item>,
    pub caliper: Option<&'a Item>,
    pub pads: Option<&'a Item>,
    pub spring: Option<&'a Item>,
    pub damper: Option<&'a Item>,
}

/// What a corner's wheel rolls on (see `CornerParts::rolls`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rolls {
    /// A rim with a tire on it.
    Tire,
    /// A bare rim (of this size): hard and slippery.
    Rim(Rim),
    /// Nothing touches the ground there: no wheel (or no hub or knuckle to have one on), or a
    /// wheel without its rim.
    Nothing,
}

impl CornerParts<'_> {
    /// What the corner's wheel rolls on.
    pub fn rolls(&self, catalogue: &Catalogue) -> Rolls {
        let Some(wheel) = self.wheel else {
            return Rolls::Nothing;
        };
        let rim = wheel.fitted(catalogue, Kind::Rim).next();
        let Some(rim) = rim.and_then(|rim| rim.rim(catalogue)) else {
            return Rolls::Nothing;
        };
        match wheel.fitted(catalogue, Kind::Tire).next() {
            Some(_) => Rolls::Tire,
            None => Rolls::Rim(rim),
        }
    }

    /// The rim and tire on the corner's wheel, each if there.
    pub fn rim_and_tire(&self, catalogue: &Catalogue) -> (Option<Rim>, Option<TireSize>) {
        let Some(wheel) = self.wheel else {
            return (None, None);
        };
        let rim = (wheel.fitted(catalogue, Kind::Rim).next()).and_then(|rim| rim.rim(catalogue));
        let tire =
            (wheel.fitted(catalogue, Kind::Tire).next()).and_then(|tire| tire.tire(catalogue));
        (rim, tire)
    }

    /// What the upright and the hub weigh (kg), those that are there.
    pub fn hub_mass(&self, catalogue: &Catalogue) -> f32 {
        let mass = |part: Option<&Item>| part.map_or(0.0, |part| part.def(catalogue).mass);
        mass(self.knuckle) + mass(self.hub)
    }

    /// The hub's figures.
    pub fn hub_of(&self, catalogue: &Catalogue) -> Option<Hub> {
        match self.hub?.def(catalogue).does {
            Does::Hub(hub) => Some(hub),
            _ => None,
        }
    }

    /// The brake there, each part's figures: a caliper with pads in it, on a disc.
    pub fn brake<'b>(&'b self, catalogue: &'b Catalogue) -> Option<(Caliper, Disc, Pads)> {
        let does = |part: &'b Item| &part.def(catalogue).does;
        match (does(self.caliper?), does(self.disc?), does(self.pads?)) {
            (&Does::Caliper(caliper), &Does::Disc(disc), &Does::Pads(pads)) => {
                Some((caliper, disc, pads))
            }
            _ => None,
        }
    }

    /// What the brake's parts weigh (kg), those that are there.
    pub fn brake_mass(&self, catalogue: &Catalogue) -> f32 {
        let parts = [self.caliper, self.disc, self.pads].into_iter().flatten();
        // (Added up finely, for a sum of tenths to come out as one.)
        let mass: f64 = parts.map(|part| f64::from(part.def(catalogue).mass)).sum();
        mass as f32
    }

    /// Why the brake's parts don't go together, if they don't: a disc whose bore doesn't go over
    /// the hub's centre, or one the caliper isn't made for.
    pub fn brake_misfit(&self, catalogue: &Catalogue) -> Option<String> {
        let Does::Disc(disc) = self.disc?.def(catalogue).does else {
            return None;
        };
        let what = if disc.drum() { "drum" } else { "disc" };
        if let Some(hub) = self.hub_of(catalogue)
            && !disc.goes_on(hub.bore)
        {
            return Some(format!(
                "the brake {what}'s {:.1} mm bore doesn't go over the hub's {:.1} mm centre",
                disc.bore,
                f32::from(hub.bore) / 10.0
            ));
        }
        let Does::Caliper(caliper) = self.caliper?.def(catalogue).does else {
            return None;
        };
        (!caliper.goes_over(&disc)).then(|| {
            let (holder, takes) = match caliper.drum() {
                true => ("brake's backing plate", "drums"),
                false => ("brake caliper", "discs"),
            };
            format!(
                "the {holder} takes {} {takes}, and the {what} on the hub is {}",
                crate::physics::brakes::size_label(caliper.takes),
                disc.label()
            )
        })
    }

    /// The spring there, as it's made and its size.
    pub fn spring_of(&self, catalogue: &Catalogue) -> Option<(springs::Spring, springs::Sprung)> {
        match (
            &self.spring?.def(catalogue).does,
            self.spring?.size(catalogue)?,
        ) {
            (&Does::Spring { made, .. }, Size::Spring(size)) => Some((made, size)),
            _ => None,
        }
    }

    /// The damper there, and how stiff it is (N·s/m: `AxleSetup::damping`).
    pub fn damper_of(&self, catalogue: &Catalogue) -> Option<(springs::Damper, f32)> {
        match (
            &self.damper?.def(catalogue).does,
            self.damper?.size(catalogue)?,
        ) {
            (&Does::Damper(made), Size::Damper(damping)) => Some((made, damping)),
            _ => None,
        }
    }

    /// Why the spring doesn't go on the damper there, if it doesn't.
    pub fn spring_misfit(&self, catalogue: &Catalogue) -> Option<String> {
        let Does::Spring { made, coilover } = &self.spring?.def(catalogue).does else {
            return None;
        };
        let (damper, _) = self.damper_of(catalogue)?;
        damper.misfit(made, *coilover)
    }

    /// How far the wheel's middle stands out of the knuckle's bearing (m; `wheels::out`), with
    /// a hub and a rim.
    pub fn out(&self, catalogue: &Catalogue) -> Option<f32> {
        let (hub, (rim, _)) = (self.hub_of(catalogue)?, self.rim_and_tire(catalogue));
        Some(crate::wheels::out(hub.face, &rim?))
    }

    /// Why the rim doesn't bolt to the hub, if it doesn't.
    pub fn misbolt(&self, catalogue: &Catalogue) -> Option<String> {
        let (hub, (rim, _)) = (self.hub_of(catalogue)?, self.rim_and_tire(catalogue));
        rim?.misbolt(hub.bolts, hub.bore)
    }
}

/// The parts at each of `car`'s (a car's tree) corners, in `CORNERS`' order: the shell's
/// knuckle, spring and damper slots, the `n`th slot of each kind at corner `n`, fitted or
/// not, and the hub, the wheel and the brake on each knuckle.
pub fn corner_parts<'a>(catalogue: &'a Catalogue, car: &'a Item) -> [CornerParts<'a>; 4] {
    let mut corners = [CornerParts::default(); 4];
    let mut counts = [0usize; 3];
    let Some(def) = catalogue.defs.get(car.def) else {
        return corners;
    };
    for (slot, item) in def.slots.iter().zip(&car.slots) {
        let kind = match slot.kind {
            Kind::Knuckle => 0,
            Kind::Spring => 1,
            Kind::Damper => 2,
            _ => continue,
        };
        let n = counts[kind];
        counts[kind] += 1;
        let Some(corner) = corners.get_mut(n) else {
            continue;
        };
        let place = match kind {
            0 => &mut corner.knuckle,
            1 => &mut corner.spring,
            _ => &mut corner.damper,
        };
        *place = item.as_ref();
    }
    for corner in &mut corners {
        corner.hub = (corner.knuckle).and_then(|on| on.fitted(catalogue, Kind::Hub).next());
        corner.wheel = (corner.hub).and_then(|on| on.fitted(catalogue, Kind::Wheel).next());
        corner.disc = (corner.hub).and_then(|on| on.fitted(catalogue, Kind::Disc).next());
        corner.caliper = (corner.knuckle).and_then(|on| on.fitted(catalogue, Kind::Caliper).next());
        corner.pads = (corner.caliper).and_then(|on| on.fitted(catalogue, Kind::Pads).next());
    }
    corners
}

/// The spring and the damper `car` has at `axle` (0 front), each the first of its corners' that has
/// one (the left one's, as the simulation goes), and the damper's perch (mm up); on an axle without
/// any the ones its chassis leaves the factory with stand in.
pub fn springing(catalogue: &Catalogue, car: &Item, axle: usize) -> Option<Springing> {
    let corners = corner_parts(catalogue, car);
    let factory = match car.def(catalogue).does {
        Does::Chassis(c) => factory_car(catalogue, c).map(|car| corner_parts(catalogue, car)),
        _ => None,
    };
    let own = &corners[2 * axle..2 * axle + 2];
    let pair = || {
        own.iter()
            .chain((factory.iter()).map(|factory| &factory[2 * axle]))
    };
    let (spring, size) = pair().find_map(|corner| corner.spring_of(catalogue))?;
    let (damper, damping) = pair().find_map(|corner| corner.damper_of(catalogue))?;
    Some(Springing {
        spring,
        size,
        damper,
        damping,
    })
}

/// What an axle rides on (`springing`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Springing {
    pub spring: springs::Spring,
    pub size: springs::Sprung,
    pub damper: springs::Damper,
    /// N·s/m.
    pub damping: f32,
}

/// The camber (degrees) `car`'s `axle` leaves the factory with on the dampers it has: the trim's of
/// its chassis with the same, else the base one's.
pub fn factory_camber(catalogue: &Catalogue, car: &Item, axle: usize) -> Option<f32> {
    let Does::Chassis(c) = car.def(catalogue).does else {
        return None;
    };
    let on = |car: &Item| {
        let corner = corner_parts(catalogue, car)[2 * axle];
        let damper = corner.damper.map(|damper| (damper.def, damper.variant));
        (
            damper,
            corner
                .knuckle
                .and_then(|knuckle| knuckle.knobs.first().copied()),
        )
    };
    let (damper, _) = on(car);
    let trims = trims_of(catalogue, c);
    let alike = trims
        .iter()
        .find(|trim| damper.is_some() && on(&trim.car).0 == damper);
    on(&alike.copied().or(base_trim(catalogue, c))?.car).1
}

/// Whether some damper that goes into the slot `dampers` (a corner's on the shell) takes the spring
/// `def`: a coilover spring is for the cars that have coilovers made for them.
pub fn spring_for(catalogue: &Catalogue, dampers: &SlotDef, def: &PartDef) -> bool {
    let Does::Spring { made, coilover } = &def.does else {
        return true;
    };
    catalogue.defs.iter().any(|damper| match &damper.does {
        Does::Damper(on) => dampers.takes(damper) && on.misfit(made, *coilover).is_none(),
        _ => false,
    })
}

/// Which of a car's corners (`CORNERS`) the slot at `path` in `car` (a car's tree) is at, if it's
/// at one: its knuckle's, spring's or damper's slot on the shell, or one below.
pub fn corner_of(catalogue: &Catalogue, car: &Item, path: &[u8]) -> Option<usize> {
    let slots = &car.def(catalogue).slots;
    let top = usize::from(*path.first()?);
    let kind = slots.get(top)?.kind;
    let corner = matches!(kind, Kind::Knuckle | Kind::Spring | Kind::Damper);
    (corner && car.def(catalogue).kind == Kind::Chassis)
        .then(|| slots[..top].iter().filter(|slot| slot.kind == kind).count())
}

/// What the slot at `path` in `car` (a car's tree, or a loose part's) is called: with its corner
/// where the part it's on is alike at every one ("Wheel, front left").
pub fn slot_name(catalogue: &Catalogue, car: &Item, path: &[u8]) -> Option<String> {
    let (&last, rest) = path.split_last()?;
    let holder = crate::fitting::item_at(car, rest)?;
    let slot = holder.def(catalogue).slots.get(usize::from(last))?;
    let corner = corner_of(catalogue, car, path).filter(|_| !rest.is_empty());
    Some(match corner.and_then(|n| CORNERS.get(n)) {
        Some(corner) => format!("{}, {corner}", slot.name),
        None => slot.name.clone(),
    })
}

/// Whether `disc` is one for a corner whose upright (its definition) is `knuckle`, on the hub `hub`:
/// it goes over the hub's centre, and a caliper made for that upright takes it.
pub fn disc_for(catalogue: &Catalogue, knuckle: &PartDef, hub: Hub, disc: &Disc) -> bool {
    let holds = |def: &PartDef| {
        matches!(&def.does, Does::Caliper(caliper) if caliper.goes_over(disc))
            && knuckle.slots.iter().any(|slot| slot.takes(def))
    };
    disc.goes_on(hub.bore) && catalogue.defs.iter().any(holds)
}

/// The line pressure at `car`'s front and rear brakes with the pedal floored (Pa): what its master
/// cylinder and booster make.
pub fn brake_pressures(catalogue: &Catalogue, car: &Item) -> [f32; 2] {
    let does = |kind| (car.fitted(catalogue, kind).next()).map(|item| &item.def(catalogue).does);
    let master = match does(Kind::MasterCylinder) {
        Some(Does::MasterCylinder(master)) => Some(*master),
        _ => None,
    };
    let booster = match does(Kind::Booster) {
        Some(Does::Booster(booster)) => Some(*booster),
        _ => None,
    };
    crate::physics::brakes::pressures(master, booster)
}

/// How much more air the ducts fitted to `car` blow on the front and the rear brakes (a share of
/// what driving moves past them; none without any).
pub fn brake_ducts(catalogue: &Catalogue, car: &Item) -> [f32; 2] {
    let mut axles = (car.def(catalogue).slots.iter().zip(&car.slots))
        .filter(|(slot, _)| slot.kind == Kind::BrakeDucts)
        .map(
            |(_, ducts)| match ducts.as_ref().map(|ducts| &ducts.def(catalogue).does) {
                Some(Does::BrakeDucts(more)) => *more,
                _ => 0.0,
            },
        );
    [0, 1].map(|_| axles.next().unwrap_or(0.0))
}

/// The radiator, its fans and the intercooler on `car`, those that are there.
pub fn cooling_parts(
    catalogue: &Catalogue,
    car: &Item,
) -> (Option<Radiator>, Option<Fans>, Option<Cooler>) {
    let effects = |slot: usize| {
        let part = car.fitted(catalogue, Kind::EnginePart(slot)).next();
        let effects = part.and_then(|part| match part.def(catalogue).does {
            Does::EnginePart { slot, part } => Some(&catalogue.slots[slot].parts[part].effects),
            _ => None,
        });
        effects.into_iter().flatten()
    };
    let radiator = effects(RADIATOR).find_map(|effect| match effect {
        Effect::Radiator(radiator) => Some(*radiator),
        _ => None,
    });
    let cooler = effects(INTERCOOLER).find_map(|effect| match effect {
        Effect::Cooler(cooler) => Some(*cooler),
        _ => None,
    });
    let fans = (car.fitted(catalogue, Kind::EnginePart(RADIATOR)).next())
        .and_then(|radiator| radiator.fitted(catalogue, Kind::Fans).next())
        .and_then(|fans| match fans.def(catalogue).does {
            Does::Fans(fans) => Some(fans),
            _ => None,
        });
    (radiator, fans, cooler)
}

/// What of `car`'s nose lets the air to its cooling: its own openings, its bumper's and its
/// bonnet's; a nose without its bumper is open (`BARE_NOSE`), an engine bay without its bonnet
/// as a big scoop is.
pub fn openings(catalogue: &Catalogue, car: &Item) -> Openings {
    let Does::Chassis(c) = car.def(catalogue).does else {
        return Openings::default();
    };
    let [front, side] = catalogue.chassis[c].cooling.openings;
    // (What a panel lets in; none: `bare`; no place for one: nothing.)
    let of = |panel: Panel, bare: [f32; 2]| {
        let slots = car.def(catalogue).slots.iter().zip(&car.slots);
        let mut panels = slots.filter(|(slot, _)| slot.kind == Kind::Body(panel));
        match panels.next() {
            Some((_, Some(part))) => match part.def(catalogue).does {
                Does::Body(aero) => aero.openings,
                _ => [0.0; 2],
            },
            Some((_, None)) => bare,
            None => [0.0; 2],
        }
    };
    let bumper = of(Panel::FrontBumper, BARE_NOSE);
    // (A shell with openings of its own has its cooling behind those.)
    let beside = |own: f32, bumper: f32| if own > 0.0 { own } else { bumper };
    Openings {
        front: beside(front, bumper[0]),
        top: of(Panel::Bonnet, [BARE_NOSE[0], 0.0])[0],
        side: beside(side, bumper[1]),
    }
}

/// The drag (m²) of what `car`'s bumper and bonnet are open more than its chassis' own.
pub fn openings_drag(catalogue: &Catalogue, car: &Item) -> f32 {
    let Does::Chassis(c) = car.def(catalogue).does else {
        return 0.0;
    };
    let Some(factory) = factory_car(catalogue, c) else {
        return 0.0;
    };
    let open = |car: &Item, panel: Panel| {
        let part = car.fitted(catalogue, Kind::Body(panel)).next()?;
        match part.def(catalogue).does {
            Does::Body(aero) => Some(aero.openings[0] + aero.openings[1]),
            _ => None,
        }
    };
    // (One taken off has a drag of its own: `Panel::missing_drag`.)
    let more = [Panel::FrontBumper, Panel::Bonnet]
        .map(|panel| open(car, panel).zip(open(factory, panel)))
        .map(|open| open.map_or(0.0, |(now, factory)| now - factory));
    OPENING_DRAG * (more[0] + more[1])
}

/// What `car`'s radiator, fans and intercooler do in the air that gets to them.
pub fn cooling(catalogue: &Catalogue, car: &Item) -> InCar {
    let (radiator, fans, cooler) = cooling_parts(catalogue, car);
    InCar::of(
        &openings(catalogue, car),
        radiator.as_ref(),
        fans.as_ref(),
        cooler.as_ref(),
    )
}

/// Why `car`'s cooling doesn't go together, if it doesn't: fans too big for the radiator, an
/// intercooler the shell has no place for.
pub fn cooling_misfit(catalogue: &Catalogue, car: &Item) -> Option<String> {
    let (radiator, fans, cooler) = cooling_parts(catalogue, car);
    if let (Some(fans), Some(radiator)) = (&fans, &radiator)
        && let Some(why) = fans.misfit(radiator)
    {
        return Some(why);
    }
    let Does::Chassis(c) = car.def(catalogue).does else {
        return None;
    };
    let made = &catalogue.chassis[c];
    let layout = cooler?.layout;
    (!made.cooling.takes(layout)).then(|| {
        let place = match layout {
            Layout::Front => "ahead of its radiator",
            Layout::Top => "on top of its engine",
            Layout::Side => "behind a corner opening",
        };
        format!(
            "The intercooler is a {} one, and the {} has no room {place}",
            layout.name(),
            made.name
        )
    })
}

/// `car`'s fuel tank and the pump in it, those that are there.
pub fn fuel_parts(catalogue: &Catalogue, car: &Item) -> (Option<Tank>, Option<Pump>) {
    let Some(part) = car.fitted(catalogue, Kind::FuelTank).next() else {
        return (None, None);
    };
    let Does::FuelTank(tank) = part.def(catalogue).does else {
        return (None, None);
    };
    let pump = part.fitted(catalogue, Kind::FuelPump).next();
    let pump = pump.and_then(|pump| match pump.def(catalogue).does {
        Does::FuelPump(pump) => Some(pump),
        _ => None,
    });
    (Some(tank), pump)
}

/// The anti-roll bar fitted to `car`'s `axle` (0 front), if there's one.
pub fn bar_of<'a>(catalogue: &'a Catalogue, car: &'a Item, axle: usize) -> Option<&'a Item> {
    (car.find_all(catalogue, Kind::AntiRollBar).into_iter())
        .find(|bar| bar.def(catalogue).does_axle() == Some(axle))
}

/// Why a car's front knuckles don't go together, if they don't: both must be the same
/// kind, or the wheels would turn by different angles.
pub fn knuckle_misfit(catalogue: &Catalogue, car: &Item) -> Option<String> {
    let corners = corner_parts(catalogue, car);
    let [left, right] = [corners[0], corners[1]].map(|corner| corner.knuckle.map(|item| item.def));
    (left? != right?).then(|| "Both front steering knuckles must be the same kind".into())
}

/// What a body part does to the air flowing round the car (see `CarSetup::aero`). The
/// chassis' own drag is with its stock body; a piece taken off adds its panel's
/// `Panel::missing_drag`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aero {
    /// Drag area it adds (m²; less than nothing: it smooths the flow).
    pub drag: f32,
    /// Downforce area (lift coefficient times area, m²) it gives over the front and the
    /// rear axle, with the body at its design ride height.
    pub downforce: [f32; 2],
    /// Ground effect: the share its downforce grows by per centimetre the body comes nearer
    /// the ground at its axle (a splitter, skirts, a diffuser; none for a wing).
    pub ground: f32,
    /// A wing whose angle is its first knob (degrees): `downforce` and `drag` are at
    /// `WING_REFERENCE` (see `Aero::at_angle`).
    pub wing: bool,
    /// The air it lets in (free areas, m²): a front bumper's to the radiator, and to the corners; a
    /// bonnet's scoop. (More of them than the factory's makes more drag: `car::with_car`.)
    pub openings: [f32; 2],
}

/// The angle a wing's numbers are given at, and the angle at which it gives no downforce
/// (degrees).
pub const WING_REFERENCE: f32 = 10.0;
pub const WING_ZERO_LIFT: f32 = -4.0;

impl Aero {
    /// What it does with its knobs at `knobs`: a wing's downforce goes with its angle of
    /// attack from where it lifts nothing, its drag partly with the square of that (what
    /// the downforce costs) and partly not (its profile).
    pub fn at(&self, knobs: &[f32]) -> Self {
        let Some(&angle) = knobs.first().filter(|_| self.wing) else {
            return *self;
        };
        let share = ((angle - WING_ZERO_LIFT) / (WING_REFERENCE - WING_ZERO_LIFT)).max(0.0);
        Self {
            drag: self.drag * (0.4 + 0.6 * share * share),
            downforce: self.downforce.map(|d| d * share),
            ..*self
        }
    }
}

impl Panel {
    /// One that no body's model has a piece for: it's only ever drawn by its own figures
    /// (`PartDef::addon`).
    #[cfg(test)]
    pub fn by_figures(self) -> bool {
        matches!(self, Panel::Canards | Panel::Flare)
    }

    /// Drag area a missing piece adds (m²): an open engine bay, a gap where a door was;
    /// mirrors only add drag, so without them there's less.
    pub fn missing_drag(self) -> f32 {
        match self {
            Panel::FrontBumper => 0.05,
            Panel::Bonnet => 0.04,
            Panel::Fender => 0.015,
            Panel::Door | Panel::RearDoor => 0.02,
            Panel::Mirror => -0.008,
            Panel::Hatch => 0.04,
            Panel::RearBumper => 0.02,
            Panel::FrontLip
            | Panel::SideSkirt
            | Panel::RearSpoiler
            | Panel::Diffuser
            | Panel::Canards
            | Panel::Flare => 0.0,
        }
    }
}

/// What wears on a part, as the simulation knows wear (`saved::Condition`): the part
/// carries it (`Item::wear`), so a part taken off keeps its wear and a new one is new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wear {
    /// Each cylinder's piston and rings (knock).
    Pistons,
    /// Each cylinder's connecting rod (fatigue).
    Rods,
    /// Each cylinder's valves (meeting the pistons when they float): in the head.
    Valves,
    /// The head gasket (overheating, pressure over what it seals).
    HeadGasket,
    /// The crank's bearings (hot oil).
    Bearings,
    /// The turbo (overspeed, a hot turbine).
    Turbo,
    /// A tire's tread, each rib's.
    Tread,
    /// A brake's pads.
    Pads,
    /// A clutch's friction plate.
    Clutch,
    /// A gearbox's gears and synchros, each forward gear's.
    Gears,
    /// A pair of drive shafts' or a prop shaft's twist (torque over what it takes).
    Shaft,
    /// Each cylinder's piston and rings scuffed on the bore (past the piston speed
    /// limit): on the internals (the pistons' material).
    Scuff,
    /// A tire's cords under its worn-through tread (`Tread::cords`): at 1 it has popped.
    /// Never from mileage.
    Cords,
    /// A charge pipe's couplers: at 1 it has come off (more boost than they hold), until it's put back
    /// on. Never from mileage.
    Coupler,
}

impl Wear {
    /// It has a value per cylinder.
    pub fn per_cylinder(self) -> bool {
        matches!(
            self,
            Wear::Pistons | Wear::Rods | Wear::Valves | Wear::Scuff
        )
    }
}

impl Wear {
    pub const ALL: [Wear; 14] = [
        Wear::Pistons,
        Wear::Rods,
        Wear::Valves,
        Wear::HeadGasket,
        Wear::Bearings,
        Wear::Turbo,
        Wear::Tread,
        Wear::Pads,
        Wear::Clutch,
        Wear::Gears,
        Wear::Shaft,
        Wear::Scuff,
        Wear::Cords,
        Wear::Coupler,
    ];
}

/// The oversizes a block can be bored to (mm over its bore): a block's and its pistons'
/// sizes (`Item::variant`), which must match.
pub const OVERSIZES: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// The most wear values an item carries (a cylinder's each of two kinds of wear, or a
/// tire's ribs).
pub const MOST_WEAR: usize = 24;

/// A setting a part has: what it's called, the range it can be set in and where it
/// starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Knob {
    pub name: String,
    pub low: f32,
    pub high: f32,
    pub default: f32,
}

/// A slot a part has for another.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotDef {
    pub name: String,
    pub kind: Kind,
    /// Must have a part (else the car can't be driven, or the part not built).
    pub required: bool,
    /// The mount it offers (a pattern's name, like `vireo.door` or `B-series head`): a
    /// part goes in iff it's of the slot's kind and goes on this mount (`takes`). None: any
    /// part of its kind.
    pub mount: Option<String>,
    /// The trade it's the work of: which shops fit parts into it.
    pub craft: Craft,
    /// The part (its id) that goes in where nothing says which (`assemble`: a gearbox's
    /// differential).
    pub stock: Option<String>,
}

impl SlotDef {
    /// Whether it's welded: what's fitted stays for good (never taken off, swapped, sold or
    /// carried again), in the car's paint.
    pub fn welded(&self) -> bool {
        self.craft == Craft::Welding
    }

    /// Whether a part of `def` goes into this slot: of its kind, and on its mount (a part
    /// naming no mounts goes on any).
    pub fn takes(&self, def: &PartDef) -> bool {
        def.kind == self.kind
            && (self.mount.as_ref())
                .is_none_or(|mount| def.mounts.is_empty() || def.mounts.contains(mount))
    }
}

/// The trades the work on a car is divided into: a slot is one's work, a shop does some of them
/// (`shops::PartsShop`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Craft {
    /// Panels, mirrors, spoilers.
    Body,
    /// What's welded into the shell for good (`SlotDef::welded`): a floor tunnel, flares.
    Welding,
    /// Seats and sound deadening.
    Interior,
    /// The ECU, instruments, sensors for them, the horn.
    Electronics,
    /// Wheels on the hubs, and rims and tires.
    Wheels,
    Brakes,
    /// Springs, dampers, bars, bushings, knuckles and hubs, the front subframe.
    Suspension,
    /// Gearboxes, clutches, axle drives, differentials, shafts, the rear subframe.
    Drivetrain,
    /// Whole engines and the mounts they're on.
    Engines,
    /// What's in a block, its head, and what's in that.
    EngineInsides,
    /// What's bolted onto an engine: intake, injectors, flywheel, supercharger, knock sensor; and the
    /// fuel tank and its pump, which feed it.
    BoltOns,
    /// Exhaust manifolds, turbos and their valve, and all after them, with their sensors.
    Exhaust,
    Cooling,
}

impl Craft {
    pub const ALL: [Craft; 13] = [
        Craft::Body,
        Craft::Welding,
        Craft::Interior,
        Craft::Electronics,
        Craft::Wheels,
        Craft::Brakes,
        Craft::Suspension,
        Craft::Drivetrain,
        Craft::Engines,
        Craft::EngineInsides,
        Craft::BoltOns,
        Craft::Exhaust,
        Craft::Cooling,
    ];
}

/// A part there is.
#[derive(Clone, Debug, PartialEq)]
pub struct PartDef {
    /// Stable, for saved cars and items: e.g. `vireo.bonnet`, `b-series.pistons.b16`.
    pub id: String,
    /// Who makes it (its place in the catalogue's `makers`; none: the wheel, a "None", a part
    /// made to measure).
    pub maker: Option<usize>,
    pub name: String,
    pub kind: Kind,
    pub does: Does,
    /// The mounts it goes on (see `SlotDef::mount`); none: any slot of its kind.
    pub mounts: Vec<String>,
    /// The sizes and versions it's sold in (an item's `variant` is one's place here, and
    /// it's saved by the name); empty: one (or the bore sizes).
    pub variants: Vec<Variant>,
    /// The box it's packed in: length, width, height (m).
    pub size: [f32; 3],
    pub mass: f32,
    /// In cents.
    pub price: u32,
    /// Painted (in the catalogue's `paints`, each item its own).
    pub painted: bool,
    /// Stands for nothing fitted, in a slot the engine needs filled (no turbo): taking a
    /// part off puts it in, and it's never sold or carried.
    pub absent: bool,
    /// What wears on it, the kinds the simulation wears (each kind's values one after
    /// another in `Item::wear`, see `wear_spans`).
    pub wear: Vec<Wear>,
    /// How many cylinders the engine it's made for has (its per-cylinder wear's values);
    /// 0: not made for one engine.
    pub cylinders: u8,
    /// Comes in the bore sizes (`OVERSIZES`): a block, and the pistons for it.
    pub bores: bool,
    /// What it needs another part of the car to provide (a Roots blower, a bonnet with a
    /// cut-out to stick through), and what it provides.
    pub needs: Vec<String>,
    pub provides: Vec<String>,
    pub knobs: Vec<Knob>,
    pub slots: Vec<SlotDef>,
    /// What a body panel is made of.
    pub sheet: Option<Sheet>,
    /// What it's drawn by where it's no piece of its body's model (a wing, a splitter…).
    pub addon: Option<Box<Addon>>,
    /// A hot version's bumper, drawn as the model's other make of it (`Dress::sport`).
    pub sport: bool,
}

/// A size or version of a part: what makes it itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub name: String,
    pub size: Size,
    /// Its own mass (kg) and price (cents), where they aren't its part's.
    pub mass: Option<f32>,
    pub price: Option<u32>,
    /// A tire's load and speed indices.
    pub rating: Option<Rating>,
}

/// What a variant's size is, by the kind of part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Tire(TireSize),
    Rim(Rim),
    /// An anti-roll bar's diameter (mm).
    Bar(u8),
    /// A spring's rate and length.
    Spring(springs::Sprung),
    /// A damper's rate (N·s/m: the mean of its bump and rebound at a road's speeds,
    /// `suspension::Valving`).
    Damper(f32),
    /// An axle drive's final drive.
    Ratio(f32),
}

impl Size {
    /// How it's written.
    pub fn label(&self) -> String {
        match self {
            Size::Tire(size) => size.label(),
            Size::Rim(size) => size.fitment(),
            Size::Bar(diameter) => format!("{diameter} mm"),
            Size::Spring(size) => size.label(),
            Size::Damper(damping) => format!("{damping:.0} N·s/m"),
            Size::Ratio(ratio) => format!("{ratio:.2}:1"),
        }
    }
}

/// A stock car: a chassis as the factory builds it, the showrooms' wares.
#[derive(Clone, Debug, PartialEq)]
pub struct Trim {
    pub id: String,
    pub name: String,
    /// What its chassis is as it leaves the factory, unless a trim is named (`base_trim`).
    pub base: bool,
    /// Its chassis' stock car with its engine (`trim_of`).
    pub stock: bool,
    /// The year it's from, and what it cost new (cents; 0: not said yet, as every part's
    /// price).
    pub year: u16,
    pub price: u32,
    pub car: Item,
}

/// Parts sold as one, put together as the factory does (an engine with its long block
/// and bolt-ons): a shop's ware like a single part.
#[derive(Clone, Debug, PartialEq)]
pub struct Assembly {
    pub id: String,
    pub name: String,
    pub item: Item,
}

/// An owned part, and what's fitted into its slots.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Its definition, by its place in the catalogue's `defs`.
    pub def: usize,
    /// Its paint (in the catalogue's `paints`), if it's painted.
    pub paint: Option<usize>,
    /// Which of the sizes it comes in (rims, tires, anti-roll bars, springs, dampers, axle
    /// drives), or a long block's bore (`OVERSIZES`).
    pub variant: usize,
    /// Its definition's knobs, as set.
    pub knobs: Vec<f32>,
    /// A part (or none) for each of its definition's slots.
    pub slots: Vec<Option<Item>>,
    /// How worn it is, as its definition's `wear` says (0 new, 1 failed; a value per
    /// cylinder or rib, trailing zeros left out: none, new).
    pub wear: Vec<f32>,
    /// A made part's own shape (`PartDef::made`; none: any other part's).
    pub shape: Option<Box<Shape>>,
}

/// Why a tree doesn't make a car.
#[derive(Clone, Debug, PartialEq)]
pub struct Unfit(pub String);

impl From<Misfit> for Unfit {
    fn from(misfit: Misfit) -> Self {
        Unfit(misfit.0)
    }
}

/// Corners in the order the chassis' slots have them; axle 0 front.
pub const CORNERS: [&str; 4] = ["front left", "front right", "rear left", "rear right"];

impl PartDef {
    /// It's only made to a shape (`Item::shape`), never sold as it is.
    pub fn made(&self) -> bool {
        matches!(self.does, Does::MadePipe | Does::MadeHeader { .. })
    }

    /// The sizes it comes in, with their places, if it's a tire.
    pub fn tires(&self) -> impl Iterator<Item = (usize, TireSize)> {
        (self.variants.iter().enumerate()).filter_map(|(at, variant)| match variant.size {
            Size::Tire(size) => Some((at, size)),
            _ => None,
        })
    }

    /// The sizes it comes in, with their places, if it's a rim.
    pub fn rims(&self) -> impl Iterator<Item = (usize, Rim)> {
        (self.variants.iter().enumerate()).filter_map(|(at, variant)| match variant.size {
            Size::Rim(size) => Some((at, size)),
            _ => None,
        })
    }

    /// The place among its variants of the one of `size`, if it comes in it.
    pub fn variant_of(&self, size: Size) -> Option<usize> {
        self.variants
            .iter()
            .position(|variant| variant.size == size)
    }

    /// What one costs new in its size `variant` (cents).
    pub fn price_of(&self, variant: usize) -> u32 {
        (self.variants.get(variant).and_then(|made| made.price)).unwrap_or(self.price)
    }

    /// What `variant` of it weighs (kg): its own mass, else the part's.
    pub fn mass_of(&self, variant: usize) -> f32 {
        let own = self.variants.get(variant).and_then(|variant| variant.mass);
        own.unwrap_or(self.mass)
    }

    /// How many sizes it comes in (one for most parts).
    pub fn variant_count(&self) -> usize {
        if self.bores {
            return OVERSIZES.len();
        }
        self.variants.len().max(1)
    }

    /// How many values its kind of wear `wear` takes in `Item::wear`: one per cylinder of
    /// its engine (`damage::MAX_CYLINDERS` where it isn't made for one), a tire's ribs, a
    /// gearbox's forward gears, else one.
    pub fn wear_len(&self, wear: Wear) -> usize {
        match wear {
            _ if wear.per_cylinder() => match self.cylinders {
                0 => crate::physics::engine::damage::MAX_CYLINDERS,
                n => usize::from(n),
            },
            Wear::Tread => crate::physics::tire::RIBS,
            Wear::Gears => crate::physics::drivetrain::MAX_GEARS,
            _ => 1,
        }
    }

    /// Where each of its kinds of wear sits in an item's `wear`, in turn.
    pub fn wear_spans(&self) -> impl Iterator<Item = (Wear, std::ops::Range<usize>)> + '_ {
        let mut at = 0;
        self.wear.iter().map(move |&wear| {
            let start = at;
            at += self.wear_len(wear);
            (wear, start..at)
        })
    }
}

impl Item {
    /// Its wear of kind `wear` (as its definition `def` lays the kinds out), a value for
    /// each of the kind's places (0 where none is kept); empty if it doesn't wear so.
    pub fn wear_of(&self, def: &PartDef, wear: Wear) -> Vec<f32> {
        (def.wear_spans().find(|(kind, _)| *kind == wear))
            .map(|(_, span)| span.map(|i| self.wear.get(i).copied().unwrap_or(0.0)))
            .map_or_else(Vec::new, Iterator::collect)
    }

    /// Its wear set kind by kind (as its definition `def` lays them out) to `values` of
    /// each (cut or filled with zeros to the kind's length), trailing zeros left out.
    pub fn set_wear(&mut self, def: &PartDef, mut values: impl FnMut(Wear) -> Vec<f32>) {
        let mut all = Vec::new();
        for (wear, span) in def.wear_spans() {
            let mut some = values(wear);
            some.resize(span.len(), 0.0);
            all.extend(some);
        }
        self.wear = crate::saved::trimmed(all);
    }

    /// A new item of `def` in `catalogue`: its knobs where they start, its slots empty,
    /// painted in `paint` if it's painted.
    pub fn new(catalogue: &Catalogue, def: usize, paint: usize) -> Self {
        let made = &catalogue.defs[def];
        Self {
            def,
            paint: made.painted.then_some(paint),
            variant: 0,
            knobs: made.knobs.iter().map(|knob| knob.default).collect(),
            slots: vec![None; made.slots.len()],
            wear: Vec::new(),
            shape: None,
        }
    }

    /// A part made to `shape`, of `def` (`PartDef::made`).
    pub fn made(catalogue: &Catalogue, def: usize, shape: Shape) -> Self {
        Self {
            shape: Some(Box::new(shape)),
            ..Self::new(catalogue, def, 0)
        }
    }

    /// Whether it has a shape of its own exactly where its definition has none, and one that can be
    /// what it is.
    pub fn shape_fits(&self, catalogue: &Catalogue) -> bool {
        let def = self.def(catalogue);
        match (&self.shape, &def.does) {
            // (Nobody's makes the intake's own mouth: that's a filter's.)
            (Some(shape), Does::MadePipe) => {
                let open = |pipe: &crate::physics::exhaust::Pipe| pipe.ends[1].open();
                let air = matches!(def.kind, Kind::Piping(stage) if stage.takes_air());
                shape.is_pipe() && !(air && shape.part.pipes.iter().any(open))
            }
            (Some(shape), Does::MadeHeader { .. }) => shape.is_header(def.cylinders.into()),
            (shape, _) => shape.is_none() && !def.made(),
        }
    }

    /// Its pipes, if it's a part of the exhaust after the manifold or of the intake: its own or its
    /// definition's.
    pub fn piping<'a>(&'a self, catalogue: &'a Catalogue) -> Option<&'a Piping> {
        match &self.def(catalogue).does {
            Does::Piping(part) => Some(part),
            Does::MadePipe => self.shape.as_ref().map(|shape| &shape.part),
            _ => None,
        }
    }

    /// Its shape, if it's a header made for one car.
    pub fn header(&self, catalogue: &Catalogue) -> Option<&Shape> {
        match self.def(catalogue).does {
            Does::MadeHeader { .. } => self.shape.as_deref(),
            _ => None,
        }
    }

    /// It, as much of the shapes made for it as others see.
    pub fn reduce_shapes(&mut self) {
        if let Some(shape) = &mut self.shape {
            **shape = shape.reduced();
        }
        for item in self.slots.iter_mut().flatten() {
            item.reduce_shapes();
        }
    }

    /// The box it's packed in on its own (m).
    pub fn packed(&self, catalogue: &Catalogue) -> [f32; 3] {
        (self.shape.as_ref()).map_or(self.def(catalogue).size, |shape| shape.packed())
    }

    pub fn def<'a>(&self, catalogue: &'a Catalogue) -> &'a PartDef {
        &catalogue.defs[self.def]
    }

    /// What its knob `name` is set to, if it has one.
    pub fn knob(&self, catalogue: &Catalogue, name: &str) -> Option<f32> {
        let at = (self.def(catalogue).knobs.iter()).position(|knob| knob.name == name)?;
        self.knobs.get(at).copied()
    }

    /// Sets its knob `name`, if it has one (within its range).
    fn set_knob(&mut self, catalogue: &Catalogue, name: &str, value: f32) {
        let knobs = &self.def(catalogue).knobs;
        if let Some(at) = knobs.iter().position(|knob| knob.name == name)
            && let Some(knob) = self.knobs.get_mut(at)
        {
            *knob = value.clamp(knobs[at].low, knobs[at].high);
        }
    }

    /// What it weighs on its own (kg).
    pub fn mass(&self, catalogue: &Catalogue) -> f32 {
        (self.shape.as_ref()).map_or_else(
            || self.def(catalogue).mass_of(self.variant),
            |shape| shape.mass(),
        )
    }

    /// What its size is, if it comes in sizes.
    pub fn size(&self, catalogue: &Catalogue) -> Option<Size> {
        let variant = self.def(catalogue).variants.get(self.variant)?;
        Some(variant.size)
    }

    /// Its size, if it's a tire.
    pub fn tire(&self, catalogue: &Catalogue) -> Option<TireSize> {
        match self.size(catalogue)? {
            Size::Tire(size) => Some(size),
            _ => None,
        }
    }

    /// The bar it is, if it's an anti-roll bar.
    pub fn roll_bar(&self, catalogue: &Catalogue) -> Option<RollBar> {
        match (self.size(catalogue)?, &self.def(catalogue).does) {
            (Size::Bar(diameter), &Does::AntiRollBar { rate, run, .. }) => Some(RollBar {
                diameter,
                rate,
                run,
            }),
            _ => None,
        }
    }

    /// Its final drive, if it's an axle drive.
    pub fn ratio(&self, catalogue: &Catalogue) -> Option<f32> {
        match self.size(catalogue)? {
            Size::Ratio(ratio) => Some(ratio),
            _ => None,
        }
    }

    /// Its size, if it's a rim.
    pub fn rim(&self, catalogue: &Catalogue) -> Option<Rim> {
        match self.size(catalogue)? {
            Size::Rim(size) => Some(size),
            _ => None,
        }
    }

    /// The parts in the slots of `kind`, in order (empty slots skipped).
    pub fn fitted<'a>(
        &'a self,
        catalogue: &'a Catalogue,
        kind: Kind,
    ) -> impl Iterator<Item = &'a Item> + 'a {
        let slots = &self.def(catalogue).slots;
        (slots.iter().zip(&self.slots))
            .filter(move |(slot, _)| slot.kind == kind)
            .filter_map(|(_, item)| item.as_ref())
    }

    /// Every part of `kind` in the tree below this one, in order (each holder's slots in
    /// turn, depth first).
    pub fn find_all<'a>(&'a self, catalogue: &'a Catalogue, kind: Kind) -> Vec<&'a Item> {
        fn walk<'a>(item: &'a Item, catalogue: &'a Catalogue, kind: Kind, out: &mut Vec<&'a Item>) {
            for child in item.slots.iter().flatten() {
                if catalogue
                    .defs
                    .get(child.def)
                    .is_some_and(|def| def.kind == kind)
                {
                    out.push(child);
                }
                walk(child, catalogue, kind, out);
            }
        }
        let mut out = Vec::new();
        walk(self, catalogue, kind, &mut out);
        out
    }

    /// The first part of `kind` in the tree below this one (see `find_all`).
    pub fn find<'a>(&'a self, catalogue: &'a Catalogue, kind: Kind) -> Option<&'a Item> {
        self.find_all(catalogue, kind).into_iter().next()
    }

    /// Whether anything in the tree has a slot of `kind`, filled or not.
    pub fn offers(&self, catalogue: &Catalogue, kind: Kind) -> bool {
        (self.all().into_iter()).any(|item| {
            (catalogue.defs.get(item.def))
                .is_some_and(|def| def.slots.iter().any(|slot| slot.kind == kind))
        })
    }

    /// Every item in the tree, this one first.
    pub fn all(&self) -> Vec<&Item> {
        let mut all = Vec::new();
        self.all_into(&mut all);
        all
    }

    /// `all`'s items added to `all`, in the same order (one list for the whole tree).
    fn all_into<'a>(&'a self, all: &mut Vec<&'a Item>) {
        all.push(self);
        for item in self.slots.iter().flatten() {
            item.all_into(all);
        }
    }

    /// What a car's tree comes to: the `CarBuild` and the engine's `Parts` (as installed)
    /// the simulation builds a car from. Parts are found by what they are wherever they
    /// hang (the corners in the order of their slots, the left one of an axle counting).
    pub fn resolve(
        &self,
        catalogue: &crate::catalogue::Shared,
    ) -> Result<(CarBuild, Parts), Unfit> {
        let Does::Chassis(chassis) = self.def(catalogue).does else {
            return Err(Unfit("not a chassis".into()));
        };
        let made = &catalogue.chassis[chassis];
        let mut build = CarBuild::factory_in(catalogue, chassis);
        build.paint = self.paint.unwrap_or(made.paint);
        // Each axle's wheels, alignment, dampers' settings and bar are its first corner's that
        // has the part (the left one, as a whole car has them); an axle with none keeps
        // the factory's figures (what isn't there counts for nothing: `CarSetup`).
        let corners = corner_parts(catalogue, self);
        for axle in 0..2 {
            let pair = [corners[2 * axle], corners[2 * axle + 1]];
            for corner in pair {
                let Some(wheel) = corner.wheel else { continue };
                let (Some(rim), Some(tire)) = (
                    wheel.fitted(catalogue, Kind::Rim).next(),
                    wheel.fitted(catalogue, Kind::Tire).next(),
                ) else {
                    continue;
                };
                let Does::Tire(compound) = tire.def(catalogue).does else {
                    return Err(Unfit("not a tire".into()));
                };
                let Does::Rim(design) = rim.def(catalogue).does else {
                    return Err(Unfit("not a rim".into()));
                };
                build.wheels[axle] = Wheel {
                    rim: (rim.rim(catalogue)).ok_or(Unfit("no such rim".into()))?,
                    design,
                    tire: (tire.tire(catalogue)).ok_or(Unfit("no such tire".into()))?,
                    compound,
                };
                build.pressure[axle] = tire.knobs[0];
                break;
            }
            if let Some(knuckle) = pair.iter().find_map(|corner| corner.knuckle) {
                (build.camber[axle], build.toe[axle]) = (knuckle.knobs[0], knuckle.knobs[1]);
            }
            // A coilover's perch, and an adjustable damper's clicks, bump and rebound (whole ones).
            if let Some(damper) = pair.iter().find_map(|corner| corner.damper) {
                let knob = |name: &str| damper.knob(catalogue, name);
                build.perches[axle] = knob(PERCH);
                build.dampers[axle] = (knob(BUMP).zip(knob(REBOUND)))
                    .map(|(bump, rebound)| [bump.round(), rebound.round()]);
            }
            if let Some(bar) = bar_of(catalogue, self, axle) {
                build.bars[axle] = (bar.roll_bar(catalogue)).ok_or(Unfit("no such bar".into()))?;
            }
        }
        if let Some(wing) = self.find(catalogue, Kind::Body(Panel::RearSpoiler))
            && let Does::Body(Aero { wing: true, .. }) = wing.def(catalogue).does
        {
            build.wing = wing.knobs.first().copied().unwrap_or(0.0);
        }
        if let Some(problem) = knuckle_misfit(catalogue, self) {
            return Err(Unfit(problem));
        }
        if let Some(problem) = bay_problem(catalogue, self) {
            return Err(Unfit(problem));
        }
        // The engine and its gearbox: in the car's own bay, or in an engine subframe's.
        // What's missing of the drive leaves the factory's figures standing in (nothing
        // is driven then: `driveline`).
        let holder = powertrain(catalogue, self);
        build.rear_bay = (!std::ptr::eq(holder, self)).then_some(holder.def);
        if let Some(valve) = self.fitted(catalogue, Kind::BrakeValve).next() {
            build.brake_balance = Some(valve.knobs.first().copied().unwrap_or(0.0));
        }
        // Camber and caster plates for top mounts: the front's camber further, its caster
        // their knob.
        if let Some(plates) = self.fitted(catalogue, Kind::TopMounts).next()
            && let Does::TopMounts(Some(made)) = plates.def(catalogue).does
        {
            build.plates = Some(made);
            build.caster = plates.knobs.first().copied().unwrap_or(0.0);
        }
        build.deadening = match self
            .find(catalogue, Kind::Deadening)
            .map(|item| &item.def(catalogue).does)
        {
            Some(Does::Deadening(share)) => *share,
            _ => 0.0,
        };
        if let Some(gearbox) = holder.find(catalogue, Kind::Gearbox) {
            let Does::Gearbox(g) = gearbox.def(catalogue).does else {
                return Err(Unfit("not a gearbox".into()));
            };
            build.gearbox = g;
        }
        build.final_drive = final_drive(catalogue, self).unwrap_or(made.final_drive);
        if let Some(clutch) = self.find(catalogue, Kind::Clutch) {
            let Does::Clutch(clutch) = clutch.def(catalogue).does else {
                return Err(Unfit("not a clutch".into()));
            };
            build.clutch = clutch;
        }
        let Some(block) = holder.find(catalogue, Kind::LongBlock) else {
            // No engine: the chassis' first factory engine stands in, counting for nothing.
            let code = (made.engines.first()).ok_or_else(|| Unfit("no factory engine".into()))?;
            let mut parts = Parts::factory_in(catalogue, code)
                .ok_or_else(|| Unfit("no such factory engine".into()))?;
            parts.fitted = Fitted::Absent;
            return Ok((build, parts));
        };
        let Does::Block { family, version } = block.def(catalogue).does else {
            return Err(Unfit("not a block".into()));
        };
        let mut parts = Parts::of_version(catalogue, family, version);
        // An engine lacking a part it needs is dead weight: what's there is in the parts,
        // the factory's stands in for what isn't.
        if engine_lacks(catalogue, self).is_some() {
            parts.fitted = Fitted::Lacking;
        }
        if let Some(head) = block.find(catalogue, Kind::Head) {
            let Does::Head {
                family: head_family,
                head: h,
            } = head.def(catalogue).does
            else {
                return Err(Unfit("not a cylinder head".into()));
            };
            if head_family != family {
                return Err(Unfit("the cylinder head is made for another engine".into()));
            }
            parts.head = h;
        }
        parts.bore = block.variant.min(OVERSIZES.len() - 1);
        if let Some(ecu_item) = self.find(catalogue, Kind::Ecu) {
            let Does::Ecu(ecu) = ecu_item.def(catalogue).does else {
                return Err(Unfit("not an ECU".into()));
            };
            parts.ecu = ecu;
            // A carburettor's jets and advance are its knobs.
            if let Ok(knobs) = <[f32; 4]>::try_from(&ecu_item.knobs[..]) {
                parts.carburettor = Carburettor::from_knobs(knobs);
            }
        }
        if let [intake, exhaust, boost, ..] = block.knobs[..] {
            (parts.intake_timing, parts.exhaust_timing, parts.boost) = (intake, exhaust, boost);
        }
        if let Some(why) = engine_misfit(catalogue, block) {
            return Err(Unfit(why));
        }
        let manifold = block.find(catalogue, Kind::Manifold);
        if let Some(manifold) = manifold {
            let made_for = match manifold.def(catalogue).does {
                Does::Manifold {
                    family,
                    manifold: m,
                } => {
                    parts.manifold = m;
                    family
                }
                Does::MadeHeader { family } => {
                    let shape = manifold.header(catalogue);
                    let shape = shape.ok_or_else(|| Unfit("a header without a shape".into()))?;
                    parts.header = Header::Made(Manifold::made(&shape.gathers()));
                    family
                }
                _ => return Err(Unfit("not an exhaust manifold".into())),
            };
            if made_for != family {
                return Err(Unfit(
                    "the exhaust manifold is made for another engine".into(),
                ));
            }
        } else {
            parts.header = Header::Open;
        }
        // The turbos on its mounts (all the same, `engine_misfit` saw to that).
        let turbo = (manifold.and_then(|manifold| manifold.find(catalogue, Kind::Turbo)))
            .map(|turbo| &turbo.def(catalogue).does);
        // Engine parts sit wherever they hang, on the engine or in the car (the engine's
        // first), turbos on the manifold's mounts (none: the part that stands
        // for none). A part missing leaves the factory's (the engine lacks it).
        for (slot, chosen) in parts.chosen.iter_mut().enumerate() {
            if catalogue.slots[slot].mounted {
                *chosen = match turbo {
                    Some(&Does::EnginePart { slot: s, part }) if s == slot => part,
                    _ => catalogue.slots[slot].none.unwrap_or(0),
                };
                continue;
            }
            let kind = Kind::EnginePart(slot);
            let Some(part) = (block.find(catalogue, kind)).or_else(|| self.find(catalogue, kind))
            else {
                // (Nor is there a factory's where the head or the manifold fitted has no place for
                // one, or where one with bosses is left without port injectors on a head with
                // direct injection.)
                let direct = block.offers(catalogue, Kind::EnginePart(DIRECT_INJECTORS));
                if INJECTING.contains(&slot)
                    && (!block.offers(catalogue, kind) || slot == INJECTORS && direct)
                    && let Some(none) = catalogue.slots[slot].none
                {
                    *chosen = none;
                }
                continue;
            };
            let Does::EnginePart { part, .. } = part.def(catalogue).does else {
                return Err(Unfit("not an engine part".into()));
            };
            *chosen = part;
        }
        // (Without a boss for it, an EGT probe has nowhere to go into the pipe.)
        if let Some(shape) = manifold.and_then(|manifold| manifold.header(catalogue))
            && !shape.has(Boss::Egt)
            && let Some(none) = catalogue.slots[EGT_PROBE].none
        {
            parts.chosen[EGT_PROBE] = none;
        }
        let mut parts = build.install(parts)?;
        // The exhaust, as it's laid from this engine's outlets on.
        parts.exhaust = crate::geometry::exhaust::line(catalogue, made, self, &parts.hardware());
        parts.intake = crate::geometry::intake::breath(catalogue, made, self, &parts.hardware());
        parts.cooling = Some(cooling(catalogue, self));
        parts.fuel_pump = fuel_parts(catalogue, self).1;
        Ok((build, parts))
    }
}

impl PartDef {
    /// The axle it's an anti-roll bar of, if it's one.
    pub fn does_axle(&self) -> Option<usize> {
        match self.does {
            Does::AntiRollBar { axle, .. } => Some(axle),
            _ => None,
        }
    }
}

/// The chassis whose own slots take `def` (what a loose part is made for, as far as the
/// shell decides it: body panels, anti-roll bars, subframes…), if one does.
pub fn chassis_for(catalogue: &Catalogue, def: &PartDef) -> Option<usize> {
    (catalogue.defs.iter())
        .filter(|shell| shell.kind == Kind::Chassis && shell.slots.iter().any(|s| s.takes(def)))
        .find_map(|shell| match shell.does {
            Does::Chassis(c) => Some(c),
            _ => None,
        })
}

/// Why `item`'s tree breaks the rules of what goes where, if it does: a part in a slot
/// that doesn't take it (another kind, or not made for its mount: a head or manifold of
/// another engine family, a body panel of another chassis), a manifold whose turbo mounts
/// aren't all empty or all the same turbo set alike, an engine with a turbo and a
/// supercharger.
pub fn engine_misfit(catalogue: &Catalogue, item: &Item) -> Option<String> {
    let def = catalogue.defs.get(item.def)?;
    let defs = |item: &Item| catalogue.defs.get(item.def);
    for (slot, fitted) in def.slots.iter().zip(&item.slots) {
        let Some(part) = fitted.as_ref().and_then(defs) else {
            continue;
        };
        if !slot.takes(part) {
            return Some(format!(
                "The {} can't go on the {}",
                part.name.to_lowercase(),
                def.name.to_lowercase()
            ));
        }
    }
    if def.kind == Kind::Manifold {
        let mounts: Vec<&Option<Item>> = (def.slots.iter().zip(&item.slots))
            .filter(|(slot, _)| slot.kind == Kind::Turbo)
            .map(|(_, turbo)| turbo)
            .collect();
        let turbos: Vec<&Item> = mounts.iter().filter_map(|turbo| turbo.as_ref()).collect();
        if let Some(first) = turbos.first() {
            if turbos.len() < mounts.len() {
                return Some(format!("The {} takes a turbo on every mount", def.name));
            }
            if (turbos.iter()).any(|turbo| turbo.def != first.def || turbo.knobs != first.knobs) {
                return Some(format!("The turbos on the {} must be the same", def.name));
            }
        }
    }
    if def.kind == Kind::LongBlock {
        let parts = item.all();
        let turbo = (parts.iter())
            .filter_map(|part| defs(part))
            .any(|part| part.kind == Kind::Turbo);
        // (A Roots blower, on its blower manifold, and a centrifugal supercharger, on the
        // block, are superchargers both.)
        let superchargers = (parts.iter()).filter_map(|part| defs(part)).filter(|part| {
            let Does::EnginePart { slot, part } = part.does else {
                return false;
            };
            (catalogue.slots.get(slot).and_then(|s| s.parts.get(part))).is_some_and(|part| {
                (part.effects.iter()).any(|effect| matches!(effect, Effect::Supercharger(_)))
            })
        });
        match superchargers.count() {
            0 => {}
            _ if turbo => return Some("A turbo and a supercharger don't go together".into()),
            1 => {}
            _ => return Some("Only one supercharger goes on an engine".into()),
        }
    }
    (item.slots.iter().flatten()).find_map(|child| engine_misfit(catalogue, child))
}

/// What `car`'s (a car's tree) engine lacks to run, if it lacks anything (it's then dead
/// weight, `Fitted::Lacking`; none for a car without an engine): a part it needs (a
/// required slot anywhere in the long block's tree but the clutch's, the gearbox's and the
/// exhaust manifold's, which it runs without, loudly; the car's own engine part slots and the ECU), pistons not made for the block or not
/// its oversize (`bores_mismatch`), an ECU that can't fire all its cylinders.
pub fn engine_lacks(catalogue: &Catalogue, car: &Item) -> Option<String> {
    fn missing<'a>(catalogue: &'a Catalogue, item: &Item, spare: &[Kind]) -> Option<&'a SlotDef> {
        let def = catalogue.defs.get(item.def)?;
        (def.slots.iter().zip(&item.slots))
            .filter(|(slot, _)| !spare.contains(&slot.kind))
            .find_map(|(slot, fitted)| match fitted {
                None => slot.required.then_some(slot),
                Some(child) => missing(catalogue, child, spare),
            })
    }
    let block = powertrain(catalogue, car).find(catalogue, Kind::LongBlock)?;
    let mut spare = vec![Kind::Gearbox, Kind::Clutch, Kind::Manifold];
    // (With direct injection it runs without any in the ports.)
    if block.offers(catalogue, Kind::EnginePart(DIRECT_INJECTORS)) {
        spare.push(Kind::EnginePart(INJECTORS));
    }
    let shell = &car.def(catalogue).slots;
    let own = (shell.iter().zip(&car.slots))
        .filter(|(slot, _)| matches!(slot.kind, Kind::EnginePart(_) | Kind::Ecu))
        .find_map(|(slot, fitted)| (slot.required && fitted.is_none()).then_some(slot));
    if let Some(slot) = missing(catalogue, block, &spare).or(own) {
        // (The ECU and the Roots blower keep their capitals.)
        let name = match slot.kind {
            Kind::Ecu => slot.name.clone(),
            _ if slot.name.starts_with(crate::catalogue::ROOTS) => slot.name.clone(),
            _ => slot.name.to_lowercase(),
        };
        return Some(format!("The engine has no {name}"));
    }
    if let Some(why) = bores_mismatch(catalogue, block) {
        return Some(why);
    }
    match fuel_parts(catalogue, car) {
        (None, _) => return Some("The car has no fuel tank".into()),
        (_, None) => return Some("The fuel tank has no pump".into()),
        _ => {}
    }
    let Does::Block { family, version } = block.def(catalogue).does else {
        return None;
    };
    let cylinders = catalogue.families[family].versions[version].block.cylinders;
    let ecu = car
        .find(catalogue, Kind::Ecu)
        .map(|ecu| &ecu.def(catalogue).does);
    if let Some(&Does::Ecu(e)) = ecu
        && let Some(ecu) = catalogue.ecus.get(e)
    {
        if cylinders > ecu.model.cylinders {
            return Some(format!("The {} can't fire {cylinders} cylinders", ecu.name));
        }
        return injection_lacks(catalogue, block, ecu);
    }
    None
}

/// The engine slots a head or an intake manifold has or hasn't: what injects the fuel.
const INJECTING: [usize; 3] = [INJECTORS, DIRECT_INJECTORS, HIGH_PRESSURE_PUMP];

/// What keeps `ecu` from injecting any fuel into the engine of `block` (its tree) at all.
fn injection_lacks(catalogue: &Catalogue, block: &Item, ecu: &EcuDef) -> Option<String> {
    let head = match block.find(catalogue, Kind::Head)?.def(catalogue).does {
        Does::Head { family, head } => catalogue.families.get(family)?.heads.get(head)?,
        _ => return None,
    };
    let there = |slot: usize| {
        let part = block.find(catalogue, Kind::EnginePart(slot));
        part.is_some_and(|part| !part.def(catalogue).absent)
    };
    let drives = ecu.model.injection;
    if head.direct {
        if drives == Injection::Port {
            return Some(format!(
                "The {} doesn't drive direct injectors, which the {} injects with",
                ecu.name, head.name
            ));
        }
        if !there(DIRECT_INJECTORS) {
            return Some("The engine has no direct injectors".into());
        }
        if !there(HIGH_PRESSURE_PUMP) {
            return Some("The engine has no high-pressure pump for its direct injectors".into());
        }
    } else if drives == Injection::Direct {
        return Some(format!(
            "The {} only drives direct injectors, and the {} has no place for any",
            ecu.name, head.name
        ));
    } else if !block.offers(catalogue, Kind::EnginePart(INJECTORS))
        && block.offers(catalogue, Kind::EnginePart(THROTTLE_BODY))
    {
        return Some("The intake manifold has no place for injectors, and the head none".into());
    }
    None
}

/// What pistons made for a family's (its id) blocks of a bore (m) name as their mount (the slot
/// they go in on the rods offers none: `bores_mismatch` holds them to the block).
pub fn pistons_for(family: &str, bore: f32) -> String {
    format!("{family} pistons, {:.1} mm bore", bore * 1e3)
}

/// What pistons for the block of `def` (a long block's definition) name as their mount
/// (`pistons_for`), if it is one.
pub fn block_pistons(catalogue: &Catalogue, def: &PartDef) -> Option<String> {
    let Does::Block { family, version } = def.does else {
        return None;
    };
    let family = catalogue.families.get(family)?;
    Some(pistons_for(
        &family.id,
        family.versions.get(version)?.block.bore,
    ))
}

/// Whether `def` is pistons made for the block of `block` (a long block's definition):
/// for its family and bore. Parts that don't come in bore sizes always are.
pub fn made_for_block(catalogue: &Catalogue, def: &PartDef, block: &PartDef) -> bool {
    !def.bores || def.kind == Kind::LongBlock || {
        let made = block_pistons(catalogue, block);
        made.is_some_and(|made| def.mounts.contains(&made))
    }
}

/// Why a block in `item`'s tree has pistons (anywhere under it: on the rods on the crank)
/// not made for it (another engine's or bore's) or of another size than its bore, if one
/// has.
pub fn bores_mismatch(catalogue: &Catalogue, item: &Item) -> Option<String> {
    let def = catalogue.defs.get(item.def)?;
    if def.kind == Kind::LongBlock && def.bores {
        for part in item.all().into_iter().skip(1) {
            let Some(made) = catalogue.defs.get(part.def) else {
                continue;
            };
            if !made.bores {
                continue;
            }
            if !made_for_block(catalogue, made, def) {
                return Some(format!(
                    "The {} are made for another engine than the {}",
                    made.name.to_lowercase(),
                    def.name
                ));
            }
            if part.variant != item.variant {
                return Some(format!(
                    "The {} are for a {}; the block has a {}",
                    made.name.to_lowercase(),
                    crate::fitting::bore_name(part.variant),
                    crate::fitting::bore_name(item.variant),
                ));
            }
        }
        return None;
    }
    (item.slots.iter().flatten()).find_map(|part| bores_mismatch(catalogue, part))
}

/// Why `car`'s (a car's tree) gearbox doesn't bolt to its engine, if it doesn't (see
/// `Catalogue::bolts`): another bellhousing pattern. A car without an engine or gearbox
/// has nothing to bolt.
pub fn drivetrain_misfit(catalogue: &Catalogue, car: &Item) -> Option<String> {
    let car = powertrain(catalogue, car);
    let gearbox = car.find(catalogue, Kind::Gearbox)?;
    let Does::Gearbox(g) = gearbox.def(catalogue).does else {
        return None;
    };
    let block = car.find(catalogue, Kind::LongBlock)?;
    let Does::Block { family, .. } = block.def(catalogue).does else {
        return None;
    };
    if catalogue.bolts(g, family) {
        return None;
    }
    let (made, engine) = (&catalogue.gearboxes[g], &catalogue.families[family]);
    Some(if made.kind == GearboxKind::Transverse {
        format!(
            "The {} has a {} bellhousing and doesn't go on the {}: a transverse gearbox \
             stays with its engine family (they don't all turn the same way)",
            made.name, made.bellhousing, engine.name
        )
    } else {
        format!(
            "The {} has a {} bellhousing and doesn't bolt to the {}",
            made.name, made.bellhousing, engine.name
        )
    })
}

/// Why `car`'s (a car's tree) clutch and gearbox don't go together, if they don't: a clutch where
/// the gearbox takes a torque converter, another input shaft's splines, one too big for the
/// bellhousing. Only once the gearbox bolts to the engine (`drivetrain_misfit`).
pub fn clutch_misfit(catalogue: &Catalogue, car: &Item) -> Option<String> {
    let holder = powertrain(catalogue, car);
    let Does::Gearbox(g) = holder.find(catalogue, Kind::Gearbox)?.def(catalogue).does else {
        return None;
    };
    let Does::Clutch(k) = holder.find(catalogue, Kind::Clutch)?.def(catalogue).does else {
        return None;
    };
    clutch_misfits(&catalogue.gearboxes[g], &catalogue.clutches[k])
}

/// `clutch_misfit` of `clutch` on `gearbox`'s input shaft.
pub fn clutch_misfits(gearbox: &Gearbox, clutch: &Clutch) -> Option<String> {
    let (made, name) = (&gearbox.name, capital_kept(&clutch.name));
    let shifts = Shifts::of(&clutch.does);
    if gearbox.shifts != shifts {
        let takes = gearbox.shifts.takes();
        return Some(format!(
            "The {made} takes a {takes}, not a {}",
            shifts.takes()
        ));
    }
    if gearbox.splines != clutch.splines {
        return Some(format!(
            "The {name} doesn't go on the {made}: it's splined for a {}, that has a {}",
            clutch.splines, gearbox.splines
        ));
    }
    (clutch.diameter > gearbox.clutch_room).then(|| {
        format!(
            "The {name} doesn't fit into the {made}'s bellhousing: it's {:.0} mm wide, and there's \
             room for {:.0} mm",
            clutch.diameter, gearbox.clutch_room
        )
    })
}

/// `name` as it stands in a sentence: small, but for what's an engine's or a gearbox's.
fn capital_kept(name: &str) -> String {
    let mut letters = name.chars();
    match (letters.next(), letters.next()) {
        (Some(first), Some(second)) if second.is_lowercase() => first
            .to_lowercase()
            .chain([second])
            .chain(letters)
            .collect(),
        _ => name.into(),
    }
}

/// What holds a car's shafts at their inner end: a gearbox or an axle drive.
struct Turns<'a> {
    name: &'a str,
    drive_shafts: Option<&'a str>,
    prop_shaft: Option<&'a str>,
}

impl<'a> Turns<'a> {
    fn of(catalogue: &'a Catalogue, item: &Item) -> Option<Self> {
        let def = item.def(catalogue);
        let name = def.name.as_str();
        Some(match &def.does {
            Does::Gearbox(g) => {
                let made = &catalogue.gearboxes[*g];
                Self {
                    name,
                    drive_shafts: made.drive_shafts.as_deref(),
                    prop_shaft: made.prop_shaft.as_deref(),
                }
            }
            Does::AxleDrive(made) => Self {
                name,
                drive_shafts: Some(&made.drive_shafts),
                prop_shaft: Some(&made.prop_shaft),
            },
            _ => return None,
        })
    }
}

/// The parts at the inner ends of `car`'s drive shafts, front and rear: its gearbox or an axle
/// drive.
fn turned_by<'a>(catalogue: &'a Catalogue, car: &'a Item) -> [Option<&'a Item>; 2] {
    let gearbox = |kind: GearboxKind| {
        car.find(catalogue, Kind::Gearbox).filter(|item| {
            matches!(item.def(catalogue).does, Does::Gearbox(g) if catalogue.gearboxes[g].kind == kind)
        })
    };
    let front = car.fitted(catalogue, Kind::AxleDrive).next();
    let rear = (car.fitted(catalogue, Kind::RearSubframe).next())
        .and_then(|subframe| subframe.fitted(catalogue, Kind::AxleDrive).next());
    [
        front.or_else(|| gearbox(GearboxKind::Transverse)),
        rear.or_else(|| gearbox(GearboxKind::Transaxle)),
    ]
}

/// Why the shafts of `car` (a car's tree, the engine in its own bay) don't go into what's at their
/// ends, front, rear and prop shaft: other splines, another flange.
pub fn shaft_misfits(catalogue: &Catalogue, car: &Item) -> [Option<String>; SHAFTS] {
    let turned = turned_by(catalogue, car);
    let fitted = shafts(catalogue, car);
    let ends = |shaft: Option<&Item>, by: Option<&Item>| {
        let (shaft, by) = (shaft?.def(catalogue), Turns::of(catalogue, by?)?);
        let (has, takes) = match &shaft.does {
            Does::DriveShafts(made) => (&made.gearbox, by.drive_shafts),
            Does::PropShaft(made) => (&made.gearbox, by.prop_shaft),
            _ => return None,
        };
        // (One without any turns none: `driveline` says so.)
        let takes = takes.filter(|takes| takes != has)?;
        Some(format!(
            "The {} can't go together with the {}: that has {takes}, not {has}",
            capital_kept(&shaft.name),
            by.name
        ))
    };
    [
        ends(fitted[0], turned[0]),
        ends(fitted[1], turned[1]),
        ends(fitted[2], car.find(catalogue, Kind::Gearbox)),
    ]
}

/// Whether a shaft of `def`, as `car`'s front drive shafts, rear ones or prop shaft (`shaft`:
/// `drivetrain`'s places), goes into what turns it: true where nothing's there.
pub fn shaft_goes(catalogue: &Catalogue, car: &Item, shaft: usize, def: &PartDef) -> bool {
    let turned = turned_by(catalogue, car);
    let by = match shaft {
        PROP_SHAFT => car.find(catalogue, Kind::Gearbox),
        _ => turned[shaft.min(1)],
    };
    let Some(by) = by.and_then(|by| Turns::of(catalogue, by)) else {
        return true;
    };
    match &def.does {
        Does::DriveShafts(made) => by.drive_shafts.is_none_or(|takes| takes == made.gearbox),
        Does::PropShaft(made) => by.prop_shaft.is_none_or(|takes| takes == made.gearbox),
        _ => false,
    }
}

/// The final drive of `car` (a car's tree): its gearbox's own, or an inline one's axle drive's.
/// None where that's missing.
pub fn final_drive(catalogue: &Catalogue, car: &Item) -> Option<f32> {
    let holder = powertrain(catalogue, car);
    let Does::Gearbox(g) = holder.find(catalogue, Kind::Gearbox)?.def(catalogue).does else {
        return None;
    };
    let made = &catalogue.gearboxes[g];
    match made.kind {
        GearboxKind::Inline => {
            let subframe = car.fitted(catalogue, Kind::RearSubframe).next()?;
            subframe
                .fitted(catalogue, Kind::AxleDrive)
                .next()?
                .ratio(catalogue)
        }
        _ => made.final_drive,
    }
}

/// What a prop shaft needs (and a chassis whose floor has a tunnel, or a welded floor tunnel,
/// provides).
pub const TUNNEL: &str = "tunnel in the floor";

/// What drives the wheels, as a car's parts are fitted (see `driveline`).
#[derive(Clone, Debug, PartialEq)]
pub struct Driveline {
    pub drive: Drive,
    /// The front and the rear axle's differentials (open where there's none).
    pub differentials: [Differential; 2],
    /// The centre coupling (open without one).
    pub centre: Differential,
    /// What each front drive shaft, each rear one and the prop shaft take (N·m; infinite
    /// where none is fitted, or it says nothing).
    pub shafts: [f32; SHAFTS],
    /// Whether the engine turns any wheels (`drive`'s): an engine, a clutch, a gearbox
    /// that bolts to it with its final drive (and differential, where it has one), and
    /// the way on to an axle.
    pub driven: bool,
    /// Why fitted parts of the drive turn nothing, or nothing is driven, if so: a prop
    /// shaft with nothing to turn it or nothing to drive, a piece missing on the way to
    /// the wheels (for hints; the car is a car all the same).
    pub problem: Option<String>,
}

/// The differential an item is (open if it isn't one).
fn differential_of(catalogue: &Catalogue, item: Option<&Item>) -> Differential {
    match item.map(|item| &item.def(catalogue).does) {
        Some(Does::Differential(slip)) => slip.figures(),
        _ => Differential::OPEN,
    }
}

/// What drives `car`'s (a car's tree) wheels. A transverse gearbox drives the front axle
/// through its own differential and the front drive shafts; one with a transfer output
/// also the rear, through the centre coupling in it, when a prop shaft links it to a rear
/// axle drive with a differential and drive shafts. An inline gearbox drives only the rear,
/// through the prop shaft; a transaxle the rear through its own differential. A piece
/// missing from the way to an axle leaves that axle undriven (honestly so: nothing turns
/// it), as does a gearbox that doesn't bolt to the engine (`drivetrain_misfit`), or no
/// engine, clutch, gearbox or final drive: then nothing's `driven`.
pub fn driveline(catalogue: &Catalogue, car: &Item) -> Driveline {
    let mut line = Driveline {
        drive: Drive::Front,
        differentials: [Differential::OPEN; 2],
        centre: Differential::OPEN,
        shafts: [f32::INFINITY; SHAFTS],
        driven: false,
        problem: None,
    };
    let holder = powertrain(catalogue, car);
    let nothing = |mut line: Driveline, why: String| {
        line.driven = false;
        line.problem.get_or_insert(why);
        line
    };
    let Some(gearbox) = holder.find(catalogue, Kind::Gearbox) else {
        return nothing(line, "There's no gearbox".into());
    };
    let Does::Gearbox(g) = gearbox.def(catalogue).does else {
        return line;
    };
    let made = &catalogue.gearboxes[g];
    let own = gearbox.fitted(catalogue, Kind::Differential).next();
    let has_own = (gearbox.def(catalogue).slots.iter()).any(|slot| slot.kind == Kind::Differential);
    let own = differential_of(catalogue, own);
    let takes = |item: Option<&Item>| match item.map(|item| &item.def(catalogue).does) {
        Some(Does::DriveShafts(made)) => made.torque,
        Some(Does::PropShaft(made)) => made.torque,
        _ => f32::INFINITY,
    };
    // Why the gearbox turns nothing, if it doesn't: checked once the axles are worked
    // out (the figures stay for what's fitted).
    let gearbox_name = made.name.clone();
    let stuck = if holder.find(catalogue, Kind::LongBlock).is_none() {
        Some("There's no engine".to_string())
    } else if car.find(catalogue, Kind::Clutch).is_none() {
        Some("There's no clutch".to_string())
    } else if has_own
        && gearbox
            .fitted(catalogue, Kind::Differential)
            .next()
            .is_none()
    {
        Some(format!("The {gearbox_name} has no differential"))
    } else {
        drivetrain_misfit(catalogue, car).or_else(|| clutch_misfit(catalogue, car))
    };
    let finish = |mut line: Driveline| match stuck.clone() {
        Some(why) => nothing(line, why),
        None => {
            line.driven = true;
            line
        }
    };
    // An engine subframe's gearbox drives the rear axle through its own differential and
    // the subframe's drive shafts; the front axle is undriven.
    if !std::ptr::eq(holder, car) {
        let shafts = holder.fitted(catalogue, Kind::DriveShafts).next();
        line.drive = Drive::Rear;
        line.differentials[1] = own;
        line.shafts[REAR_SHAFTS] = takes(shafts);
        if shafts.is_none() {
            return nothing(
                line,
                format!(
                    "Nothing drives the wheels: the {} needs drive shafts from its gearbox \
                     to the rear wheels",
                    holder.def(catalogue).name.to_lowercase()
                ),
            );
        }
        return finish(line);
    }
    // A shaft whose ends go into nothing there turns nothing (told only where something turns the
    // gearbox in the first place).
    let misfits = match stuck {
        Some(_) => [const { None }; SHAFTS],
        None => shaft_misfits(catalogue, car),
    };
    let loose = misfits.iter().flatten().next().cloned();
    let [front_shafts, rear_shafts, prop] = {
        let fitted = shafts(catalogue, car);
        [0, 1, 2].map(|n| fitted[n].filter(|_| misfits[n].is_none()))
    };
    // An axle drive turns its axle with a differential in it, geared as the gearbox's own final
    // drive where that has one (or the two axles would fight each other).
    let axle_drive = |on: &Item| {
        let item = on.fitted(catalogue, Kind::AxleDrive).next()?;
        let differential = item.fitted(catalogue, Kind::Differential).next()?;
        let geared = (made.final_drive.zip(item.ratio(catalogue))).is_none_or(|(a, b)| a == b);
        geared.then(|| differential_of(catalogue, Some(differential)))
    };
    let fights = [Some(car), car.fitted(catalogue, Kind::RearSubframe).next()]
        .into_iter()
        .flatten()
        .filter_map(|on| {
            on.fitted(catalogue, Kind::AxleDrive)
                .next()?
                .ratio(catalogue)
        })
        .find(|ratio| made.final_drive.is_some_and(|own| own != *ratio))
        .map(|ratio| {
            let own = made.final_drive.unwrap_or(ratio);
            format!(
                "The axle drive's {ratio:.2}:1 and the {}'s {own:.2}:1 would have the axles fight \
                 each other",
                made.name
            )
        });
    let subframe = car.fitted(catalogue, Kind::RearSubframe).next();
    let rear = subframe
        .and_then(axle_drive)
        .filter(|_| rear_shafts.is_some());
    // A transfer output turns only through a centre coupling.
    let centre = gearbox.fitted(catalogue, Kind::Centre).next();
    let output = match made.kind {
        GearboxKind::Transverse | GearboxKind::Transaxle => made.transfer() && centre.is_some(),
        GearboxKind::Inline => true,
    };
    // A rear transaxle's prop shaft runs forward to a differential on the shell.
    let forward = made.kind == GearboxKind::Transaxle;
    let front_differential = axle_drive(car);
    let odd = loose.or(fights).filter(|_| stuck.is_none());
    if let Some(why) = &odd {
        line.problem = Some(why.clone());
    } else if let Some(prop) = prop {
        let name = prop.def(catalogue).name.to_lowercase();
        if !output {
            line.problem = Some(if made.transfer() {
                format!(
                    "The {name} has nothing to turn it: the {} needs a centre coupling",
                    made.name
                )
            } else {
                format!(
                    "The {name} has nothing to turn it: the {} has no output for one",
                    made.name
                )
            });
        } else if forward && front_differential.is_none() {
            line.problem = Some(format!(
                "The {name} has nothing to drive: it needs a front axle drive with a differential"
            ));
        } else if !forward && rear.is_none() {
            line.problem = Some(format!(
                "The {name} has nothing to drive: it needs a rear axle drive with a \
                 differential, and drive shafts"
            ));
        }
    }
    let rear = rear.filter(|_| output && prop.is_some());
    line.shafts = shafts(catalogue, car).map(takes);
    match (made.kind, rear) {
        (GearboxKind::Transverse, rear) if front_shafts.is_none() => {
            let why = "The front wheels aren't driven: there are no front drive shafts";
            match rear {
                // The centre coupling still turns the rear.
                Some(rear) => {
                    line.drive = Drive::Rear;
                    line.differentials[1] = rear;
                    line.problem.get_or_insert(why.into());
                }
                None => return nothing(line, why.into()),
            }
        }
        (GearboxKind::Transverse, None) => line.differentials[0] = own,
        (GearboxKind::Transverse, Some(rear)) => {
            let (front, coupling) = match centre.map(|centre| &centre.def(catalogue).does) {
                Some(&Does::Centre { front, coupling }) => (front, coupling),
                _ => (1.0, Differential::OPEN),
            };
            line.drive = Drive::All { front };
            line.differentials = [own, rear];
            line.centre = coupling;
        }
        (GearboxKind::Inline, rear) => {
            line.drive = Drive::Rear;
            line.differentials[1] = rear.unwrap_or(Differential::OPEN);
            if rear.is_none() {
                return nothing(
                    line,
                    format!(
                        "Nothing drives the wheels: the {} turns the rear axle through a \
                         prop shaft and a rear axle drive with a differential",
                        made.name
                    ),
                );
            }
        }
        // At the rear axle, its differential turning the rear subframe's drive shafts; with
        // a transfer output, through its centre coupling and a prop shaft forward, the
        // front differential and drive shafts too. The coupling's share of the torque is
        // the axle it's at's (the rear): `Drive::All`'s front share is the rest.
        (GearboxKind::Transaxle, _) => {
            line.drive = Drive::Rear;
            line.differentials[1] = own;
            let front =
                front_differential.filter(|_| output && prop.is_some() && front_shafts.is_some());
            if let Some(front) = front {
                let (share, coupling) = match centre.map(|centre| &centre.def(catalogue).does) {
                    Some(&Does::Centre { front, coupling }) => (front, coupling),
                    _ => (1.0, Differential::OPEN),
                };
                line.drive = Drive::All { front: 1.0 - share };
                line.differentials[0] = front;
                line.centre = coupling;
            } else if prop.is_some() && output && front_shafts.is_none() {
                line.problem.get_or_insert(
                    "The front wheels aren't driven: there are no front drive shafts".into(),
                );
            }
            if rear_shafts.is_none() {
                return nothing(
                    line,
                    format!(
                        "Nothing drives the wheels: the {} needs drive shafts to the rear \
                         wheels",
                        made.name
                    ),
                );
            }
        }
    }
    finish(line)
}

/// A car's (a car's tree) shafts, as the simulation counts them (`drivetrain::SHAFTS`): the
/// front drive shafts (in the car), the rear ones (in the rear subframe's mount) and the
/// prop shaft.
pub fn shafts<'a>(catalogue: &'a Catalogue, car: &'a Item) -> [Option<&'a Item>; SHAFTS] {
    let rear = (car.fitted(catalogue, Kind::RearSubframe).next())
        .and_then(|subframe| subframe.fitted(catalogue, Kind::DriveShafts).next());
    [
        car.fitted(catalogue, Kind::DriveShafts).next(),
        rear,
        car.fitted(catalogue, Kind::PropShaft).next(),
    ]
}

/// The tree `chassis` leaves the factory with: its base trim's.
pub fn factory_car(catalogue: &Catalogue, chassis: usize) -> Option<&Item> {
    base_trim(catalogue, chassis).map(|trim| &trim.car)
}

/// The first part of `kind` in `item`'s tree below it (depth first), to change.
#[cfg(test)]
pub fn find_mut<'a>(catalogue: &Catalogue, item: &'a mut Item, kind: Kind) -> Option<&'a mut Item> {
    for child in item.slots.iter_mut().flatten() {
        if catalogue
            .defs
            .get(child.def)
            .is_some_and(|def| def.kind == kind)
        {
            return Some(child);
        }
        if let Some(found) = find_mut(catalogue, child, kind) {
            return Some(found);
        }
    }
    None
}

/// The definition with `id`.
pub fn by_id(catalogue: &Catalogue, id: &str) -> Option<usize> {
    catalogue.defs.iter().position(|def| def.id == id)
}

/// The engine subframe fitted to `car` (a car's tree), if its rear subframe is one: its
/// place in the car's slots, the subframe, and its engine bay. It takes the room of its bay
/// (the rear bench's place, part of the hold) even while the engine is still at the front.
pub fn engine_subframe<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
) -> Option<(usize, &'a Item, &'a EngineBay)> {
    let slots = &catalogue.defs.get(car.def)?.slots;
    (slots.iter().zip(&car.slots).enumerate()).find_map(|(at, (slot, item))| {
        let item = item.as_ref().filter(|_| slot.kind == Kind::RearSubframe)?;
        match &catalogue.defs.get(item.def)?.does {
            Does::EngineSubframe(bay) => Some((at, item, bay)),
            _ => None,
        }
    })
}

/// What holds `car`'s (a car's tree) engine and gearbox: an engine subframe with an engine
/// in it, else the car itself (its own bay, the chassis').
pub fn powertrain<'a>(catalogue: &'a Catalogue, car: &'a Item) -> &'a Item {
    match engine_subframe(catalogue, car) {
        Some((_, subframe, _)) if subframe.find(catalogue, Kind::LongBlock).is_some() => subframe,
        _ => car,
    }
}

/// The room `car`'s (a car's tree) arches give the wheels of `axle` (0 front): the shell's
/// (`Chassis::room`), wider by its widebody fenders or the flares bolted on its fenders at the
/// front (as wide as the narrower side; a missing fender leaves the shell's edge) and its rear
/// flares at the rear, welded on or bolted on both sides (`Does::Arch`).
pub fn wheel_room(catalogue: &Catalogue, car: &Item, axle: usize) -> crate::wheels::WheelRoom {
    let Does::Chassis(c) = car.def(catalogue).does else {
        return crate::wheels::WheelRoom {
            diameter: 0.0,
            width: 0,
        };
    };
    let mut room = catalogue.chassis[c].room[axle.min(1)];
    let wider = |item: Option<&Item>| match item.map(|item| &item.def(catalogue).does) {
        Some(Does::Arch { wider }) => *wider,
        _ => 0,
    };
    let slots = &car.def(catalogue).slots;
    let least = |kind: Kind| {
        let mut least = None;
        for (slot, item) in slots.iter().zip(&car.slots) {
            if slot.kind == kind {
                let flare = (item.as_ref())
                    .and_then(|item| item.fitted(catalogue, Kind::Body(Panel::Flare)).next());
                let room = wider(item.as_ref()).max(wider(flare));
                least = Some(least.map_or(room, |least: u16| least.min(room)));
            }
        }
        least.unwrap_or(0)
    };
    room.width += match axle {
        0 => least(Kind::Body(Panel::Fender)),
        _ => least(Kind::Flares).max(least(Kind::Body(Panel::Flare))),
    };
    // A wider track moves the wheel out by half of what it adds: as much less width fits. So
    // does a rim with less offset.
    let further = 2.0 * wheels_out(catalogue, car)[axle.min(1)].max(0.0);
    let out = ((track_wider(catalogue, car)[axle.min(1)] + further) * 1000.0).round();
    room.width = (f32::from(room.width) - out).max(0.0) as u16;
    room
}

/// How much wider than the chassis' the subframes of `car` (a car's tree) make its track,
/// front and rear (m; `Does::FrontSubframe`, `Does::RearSubframe`): nothing without one,
/// and nothing with an engine subframe (it has the chassis' own pickup points).
pub fn track_wider(catalogue: &Catalogue, car: &Item) -> [f32; 2] {
    let of = |item: Option<&Item>| match item.map(|item| &item.def(catalogue).does) {
        Some(Does::FrontSubframe { wider, .. }) | Some(Does::RearSubframe { wider, .. }) => *wider,
        _ => 0.0,
    };
    [
        of(car.find(catalogue, Kind::FrontSubframe)),
        of(car.fitted(catalogue, Kind::RearSubframe).next()),
    ]
}

/// How much further out of the knuckles than on the factory's hubs and rims `car`'s (a car's
/// tree) wheels stand, front and rear (m a side): by the hub's face and the rim's offset (an
/// axle's first corner that has both; none with neither).
pub fn wheels_out(catalogue: &Catalogue, car: &Item) -> [f32; 2] {
    let Does::Chassis(c) = car.def(catalogue).does else {
        return [0.0; 2];
    };
    let corners = corner_parts(catalogue, car);
    std::array::from_fn(|axle| {
        let out = (corners[2 * axle..2 * axle + 2].iter()).find_map(|corner| corner.out(catalogue));
        out.map_or(0.0, |out| out - catalogue.chassis[c].offset[axle])
    })
}

/// How far apart the arms of `car` (a car's tree) hold an axle's uprights, front and rear (m), as
/// the track its factory wheels have on them: its chassis', wider by what its subframes add
/// (`track_wider`).
pub fn arms_track(catalogue: &Catalogue, car: &Item) -> [f32; 2] {
    let Does::Chassis(c) = car.def(catalogue).does else {
        return [0.0; 2];
    };
    let (made, wider) = (catalogue.chassis[c].track, track_wider(catalogue, car));
    [made[0] + wider[0], made[1] + wider[1]]
}

/// The track of `car` (a car's tree), front and rear (m), between its wheels' middles: its arms'
/// (`arms_track`), and as much further as its wheels stand out on its hubs (`wheels_out`).
pub fn track(catalogue: &Catalogue, car: &Item) -> [f32; 2] {
    let (arms, out) = (arms_track(catalogue, car), wheels_out(catalogue, car));
    [arms[0] + 2.0 * out[0], arms[1] + 2.0 * out[1]]
}

/// The linkages `car`'s (a car's tree) subframes give its axles, front and rear: an
/// engine subframe has the chassis' factory rear subframe's pickup points.
pub fn linkages(catalogue: &Catalogue, car: &Item) -> [crate::physics::suspension::Linkage; 2] {
    use crate::physics::suspension::Linkage;
    let of = |item: Option<&Item>| match item.map(|item| &item.def(catalogue).does) {
        Some(Does::FrontSubframe { linkage, .. }) | Some(Does::RearSubframe { linkage, .. }) => {
            Some(*linkage)
        }
        _ => None,
    };
    let front = of(car.find(catalogue, Kind::FrontSubframe));
    let rear = of(car.fitted(catalogue, Kind::RearSubframe).next()).or_else(|| {
        let Does::Chassis(c) = car.def(catalogue).does else {
            return None;
        };
        let factory = factory_car(catalogue, c)?;
        of(factory.fitted(catalogue, Kind::RearSubframe).next())
    });
    [
        front.unwrap_or(Linkage::Wishbone),
        rear.unwrap_or(Linkage::Wishbone),
    ]
}

/// The place in `car`'s slots of the engine subframe holding its engine, if one does.
pub fn rear_engine(catalogue: &Catalogue, car: &Item) -> Option<usize> {
    let (at, subframe, _) = engine_subframe(catalogue, car)?;
    subframe.find(catalogue, Kind::LongBlock).map(|_| at)
}

/// Why where `car`'s (a car's tree) engine sits doesn't make a car, if it doesn't: one
/// engine and one gearbox to a car, and no rear bench where an engine subframe has its
/// bay. (Front drive shafts or a prop shaft left with the engine at the rear turn
/// nothing: `driveline`.)
pub fn bay_problem(catalogue: &Catalogue, car: &Item) -> Option<String> {
    if car.find_all(catalogue, Kind::LongBlock).len() > 1 {
        return Some("One engine to a car: take the other one out first".into());
    }
    if car.find_all(catalogue, Kind::Gearbox).len() > 1 {
        return Some(
            "One gearbox to a car: the engine brings its own, or the car keeps its".into(),
        );
    }
    let (_, subframe, _) = engine_subframe(catalogue, car)?;
    let name = subframe.def(catalogue).name.to_lowercase();
    let slots = &car.def(catalogue).slots;
    if (slots.iter().zip(&car.slots))
        .any(|(slot, item)| slot.kind == Kind::Seat(Seat::RearBench) && item.is_some())
    {
        return Some(format!(
            "The rear bench's place is the engine bay of the {name}: it comes out"
        ));
    }
    None
}

/// The body's slots of `car` (a car's tree) wherever they are (a mirror's on its door),
/// each with its path from the car and what's fitted: those on a body part fitted.
pub fn body_parts<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
) -> Vec<(Vec<u8>, &'a SlotDef, Option<&'a Item>)> {
    fn walk<'a>(
        catalogue: &'a Catalogue,
        item: &'a Item,
        path: &mut Vec<u8>,
        out: &mut Vec<(Vec<u8>, &'a SlotDef, Option<&'a Item>)>,
    ) {
        for (i, (slot, fitted)) in item
            .def(catalogue)
            .slots
            .iter()
            .zip(&item.slots)
            .enumerate()
        {
            if !matches!(slot.kind, Kind::Body(_)) {
                continue;
            }
            path.push(i as u8);
            out.push((path.clone(), slot, fitted.as_ref()));
            if let Some(fitted) = fitted {
                walk(catalogue, fitted, path, out);
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(catalogue, car, &mut Vec::new(), &mut out);
    out
}

/// What cam phasers and a switching cam need (and a long block with its cams in the head
/// provides).
pub const OVERHEAD_CAMS: &str = "head with overhead cams";

/// What a Roots blower needs (and a bonnet with a cut-out provides, or no bonnet at all).
pub const BONNET_CUT_OUT: &str = "bonnet with a cut-out";

/// A part of `car` (a car's tree) that needs what no part of it provides: the part's name
/// and what it needs. A car without a bonnet has room for whatever sticks through one.
pub fn unmet_need<'a>(catalogue: &'a Catalogue, car: &Item) -> Option<(&'a str, &'a str)> {
    let all = car.all();
    let defs = || all.iter().filter_map(|item| catalogue.defs.get(item.def));
    let no_bonnet = (car.fitted(catalogue, Kind::Body(Panel::Bonnet)).next()).is_none();
    let provided = |need: &String| {
        (no_bonnet && need == BONNET_CUT_OUT) || defs().any(|def| def.provides.contains(need))
    };
    defs().find_map(|def| {
        let need = def.needs.iter().find(|need| !provided(need))?;
        Some((def.name.as_str(), need.as_str()))
    })
}

/// What's seen of a car's body: the colours of the body parts fitted to `car` (a car's
/// tree), each by its slot (the first of a pair of slots is the left one), and the
/// shell's.
pub fn dress(catalogue: &Catalogue, car: &Item) -> crate::body::Dress {
    use crate::body::Side;
    let color = |paint: Option<usize>| {
        let paint = paint.or(car.paint).unwrap_or(0);
        catalogue
            .paints
            .get(paint)
            .map_or([0.5; 3], |paint| paint.color)
    };
    // The body parts wherever they hang (a mirror on its door), each on the side of its
    // slot among a pair of them (the first the left one), else on its holder's side.
    fn walk(
        catalogue: &Catalogue,
        item: &Item,
        side: Side,
        color: &dyn Fn(Option<usize>) -> [f32; 3],
        pieces: &mut Vec<(Panel, Side, [f32; 3])>,
        addons: &mut Vec<crate::body::addons::Fitted>,
    ) {
        let slots = &item.def(catalogue).slots;
        let mut seen = Vec::new();
        for (slot, fitted) in slots.iter().zip(&item.slots) {
            let Kind::Body(panel) = slot.kind else {
                continue;
            };
            let pair = slots.iter().filter(|s| s.kind == slot.kind).count() > 1;
            let own = match seen.iter().filter(|&&p| p == panel).count() {
                0 => Side::Left,
                _ => Side::Right,
            };
            seen.push(panel);
            let sided = matches!(
                panel,
                Panel::Fender
                    | Panel::Door
                    | Panel::RearDoor
                    | Panel::Mirror
                    | Panel::SideSkirt
                    | Panel::Flare
            );
            let side = match (sided, pair) {
                (false, _) => Side::Middle,
                (true, true) => own,
                (true, false) => side,
            };
            if let Some(fitted) = fitted {
                let color_of = color(fitted.paint);
                match &fitted.def(catalogue).addon {
                    Some(addon) => addons.push(crate::body::addons::Fitted {
                        panel,
                        addon: (**addon).clone(),
                        angle: fitted.knobs.first().copied().unwrap_or(0.0),
                        side,
                        color: color_of,
                    }),
                    None => pieces.push((panel, side, color_of)),
                }
                walk(catalogue, fitted, side, color, pieces, addons);
            }
        }
    }
    let (mut pieces, mut addons) = (Vec::new(), Vec::new());
    walk(
        catalogue,
        car,
        Side::Middle,
        &color,
        &mut pieces,
        &mut addons,
    );
    // The fenders with wider arches (left first), and flares welded on at the rear.
    let slots = &car.def(catalogue).slots;
    let arch = |item: &Item| matches!(item.def(catalogue).does, Does::Arch { .. });
    let mut fenders = (slots.iter().zip(&car.slots))
        .filter(|(slot, _)| slot.kind == Kind::Body(Panel::Fender))
        .map(|(_, item)| item.as_ref().is_some_and(arch));
    let wide = [fenders.next(), fenders.next()].map(|wide| wide.unwrap_or(false));
    let sport = [Panel::FrontBumper, Panel::RearBumper].map(|panel| {
        (car.find(catalogue, Kind::Body(panel))).is_some_and(|bumper| bumper.def(catalogue).sport)
    });
    let flares = (slots.iter().zip(&car.slots))
        .filter(|(slot, _)| slot.kind == Kind::Flares)
        .find_map(|(_, item)| item.as_ref())
        .map(|flares| color(flares.paint));
    let wing = (car.find(catalogue, Kind::Body(Panel::RearSpoiler))).is_some_and(|spoiler| {
        matches!(
            spoiler.def(catalogue).does,
            Does::Body(Aero { wing: true, .. })
        )
    });
    crate::body::Dress {
        shell: color(car.paint),
        pieces,
        wing,
        wide,
        sport,
        flares,
        addons,
    }
}

/// The stock car of `catalogue`'s `chassis` with its factory engine `option`, if
/// there's one.
pub fn trim_of(catalogue: &Catalogue, chassis: usize, option: usize) -> Option<&Trim> {
    let code = catalogue.chassis.get(chassis)?.engines.get(option)?;
    catalogue.trims.iter().find(|trim| {
        let car = &trim.car;
        let block = car.find(catalogue, Kind::LongBlock);
        trim.stock
            && car.def(catalogue).does == Does::Chassis(chassis)
            && block.is_some_and(|block| match block.def(catalogue).does {
                Does::Block { family, version } => {
                    catalogue.families[family].versions[version].code == *code
                }
                _ => false,
            })
    })
}

/// The trim `catalogue`'s `chassis` is as it leaves the factory, unless one is named.
pub fn base_trim(catalogue: &Catalogue, chassis: usize) -> Option<&Trim> {
    (trims_of(catalogue, chassis).into_iter()).find(|trim| trim.base)
}

/// The stock cars of `catalogue`'s `chassis`, in the order they're shown.
pub fn trims_of(catalogue: &Catalogue, chassis: usize) -> Vec<&Trim> {
    (catalogue.trims.iter())
        .filter(|trim| trim.car.def(catalogue).does == Does::Chassis(chassis))
        .collect()
}

/// The definition doing `does` that goes into `slot`.
pub fn find(catalogue: &Catalogue, slot: &SlotDef, does: &Does) -> Option<usize> {
    (catalogue.defs.iter()).position(|def| def.does == *does && slot.takes(def))
}

/// `find` for a slot in the block of `block` (a long block's definition): pistons made for
/// it.
fn find_in_block(
    catalogue: &Catalogue,
    slot: &SlotDef,
    does: &Does,
    block: &PartDef,
) -> Option<usize> {
    (catalogue.defs.iter()).position(|def| {
        def.does == *does && slot.takes(def) && made_for_block(catalogue, def, block)
    })
}

/// `build` and `parts` (from `resolve`, changed) put into `car`, a car's tree (of the same
/// chassis; else its trim's): every part they say anything about is swapped for one doing
/// that, knobs set, wherever it hangs; the rest stays (body parts, seats, brakes). A new
/// paint goes on every painted part, as the paint shop does. Empty required slots are
/// filled (a trim being made; see `assemble_keeping`).
pub fn assemble(
    catalogue: &crate::catalogue::Shared,
    car: Option<&Item>,
    build: &CarBuild,
    parts: &Parts,
) -> Result<Item, Unfit> {
    assemble_into(catalogue, car, build, parts, true)
}

/// `assemble`, but a car's own empty slots stay empty (it lacks those parts: a shop's
/// setting changed on it); only a new part's, or a trim's, are filled.
pub fn assemble_keeping(
    catalogue: &crate::catalogue::Shared,
    car: &Item,
    build: &CarBuild,
    parts: &Parts,
) -> Result<Item, Unfit> {
    assemble_into(catalogue, Some(car), build, parts, false)
}

fn assemble_into(
    catalogue: &crate::catalogue::Shared,
    car: Option<&Item>,
    build: &CarBuild,
    parts: &Parts,
    fill: bool,
) -> Result<Item, Unfit> {
    let chassis = &catalogue.chassis[build.chassis].name;
    let same = |item: &&Item| item.def(catalogue).does == Does::Chassis(build.chassis);
    let fresh = fill || car.filter(same).is_none();
    let mut car = match car.filter(same) {
        Some(car) => car.clone(),
        None => factory_car(catalogue, build.chassis)
            .ok_or_else(|| Unfit(format!("no trim of the {chassis}")))?
            .clone(),
    };
    let repaint = car.paint != Some(build.paint);
    // With the engine in an engine subframe, the car's own bay stays empty.
    let rear = rear_engine(catalogue, &car).is_some();
    let block = Does::Block {
        family: parts.family,
        version: parts.version,
    };
    let mut settle = Settle {
        catalogue,
        build,
        parts,
        block: catalogue.defs.iter().find(|def| def.does == block),
        counts: Vec::new(),
        corner: 0,
        kept: Vec::new(),
    };
    settle.walk(&mut car, rear, fresh)?;
    if repaint {
        paint_all(&mut car, build.paint);
    }
    Ok(car)
}

/// `assemble`'s walk through a tree.
struct Settle<'a> {
    catalogue: &'a Catalogue,
    build: &'a CarBuild,
    parts: &'a Parts,
    /// The definition of the engine's block (what its pistons are made for).
    block: Option<&'a PartDef>,
    /// How many slots of each kind were settled so far (the `n`th knuckle is at corner `n`).
    counts: Vec<(Kind, usize)>,
    /// The corner of the knuckle being settled.
    corner: usize,
    /// The differential and centre coupling of the gearbox coming out, for a new one.
    kept: Vec<(Kind, usize)>,
}

impl Settle<'_> {
    fn count(&mut self, kind: Kind) -> usize {
        match self.counts.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, n)) => {
                *n += 1;
                *n - 1
            }
            None => {
                self.counts.push((kind, 1));
                0
            }
        }
    }

    /// What goes into a slot of `kind` (the `n`th of its kind), if `assemble` decides it.
    fn does(&self, kind: Kind, n: usize) -> Option<Does> {
        let (build, parts) = (self.build, self.parts);
        Some(match kind {
            Kind::Wheel => Does::Wheel,
            Kind::Rim => Does::Rim(build.wheels[self.wheel()].design),
            Kind::Tire => Does::Tire(build.wheels[self.wheel()].compound),
            Kind::AntiRollBar => {
                let axle = n.min(1);
                let RollBar { rate, run, .. } = build.bars[axle];
                Does::AntiRollBar { axle, rate, run }
            }
            Kind::Clutch => Does::Clutch(build.clutch),
            Kind::Ecu => Does::Ecu(parts.ecu),
            Kind::Gearbox => Does::Gearbox(build.gearbox),
            Kind::LongBlock => Does::Block {
                family: parts.family,
                version: parts.version,
            },
            Kind::Head => Does::Head {
                family: parts.family,
                head: parts.head,
            },
            // (One made for the car stays, and none is none.)
            Kind::Manifold if parts.header != Header::Bought => return None,
            Kind::Manifold => Does::Manifold {
                family: parts.family,
                manifold: parts.manifold,
            },
            Kind::EnginePart(slot) => Does::EnginePart {
                slot,
                part: parts.chosen[slot],
            },
            _ => return None,
        })
    }

    /// The axle of the wheel being settled.
    fn wheel(&self) -> usize {
        (self.corner / 2).min(1)
    }

    /// Sets `item`'s variant and knobs as the build says (the `n`th of its slot's kind).
    fn set(&self, item: &mut Item, kind: Kind, n: usize) -> Result<(), Unfit> {
        let (catalogue, build, parts) = (self.catalogue, self.build, self.parts);
        let axle = (n / 2).min(1);
        match kind {
            Kind::Rim => {
                let rim = build.wheels[self.wheel()].rim;
                let def = item.def(catalogue);
                item.variant = (def.variant_of(Size::Rim(rim))).ok_or_else(|| {
                    Unfit(format!("the {} isn't made in {}", def.name, rim.label()))
                })?;
            }
            Kind::Tire => {
                let wheel = self.wheel();
                let size = build.wheels[wheel].tire;
                let def = item.def(catalogue);
                item.variant = (def.variant_of(Size::Tire(size))).ok_or_else(|| {
                    Unfit(format!("the {} isn't made in {}", def.name, size.label()))
                })?;
                if let Some(pressure) = item.knobs.first_mut() {
                    *pressure = build.pressure[wheel];
                }
            }
            Kind::Knuckle => {
                if let [camber, toe, ..] = &mut item.knobs[..] {
                    (*camber, *toe) = (build.camber[axle], build.toe[axle]);
                }
            }
            Kind::Damper => {
                let [bump, rebound] = match build.dampers[axle] {
                    Some([bump, rebound]) => [Some(bump), Some(rebound)],
                    None => [None; 2],
                };
                let set = [
                    (PERCH, build.perches[axle]),
                    (BUMP, bump),
                    (REBOUND, rebound),
                ];
                for (name, value) in set {
                    if let Some(value) = value {
                        item.set_knob(catalogue, name, value);
                    }
                }
            }
            Kind::AntiRollBar => {
                let diameter = build.bars[n.min(1)].diameter;
                let def = item.def(catalogue);
                item.variant = (def.variant_of(Size::Bar(diameter))).ok_or_else(|| {
                    Unfit(format!("the {} isn't made in {diameter} mm", def.name))
                })?;
            }
            Kind::TopMounts => set_knob(catalogue, item, build.caster),
            Kind::BrakeValve => {
                set_knob(catalogue, item, build.brake_balance.unwrap_or(0.0));
            }
            Kind::LongBlock => {
                item.variant = parts.bore;
                if let [intake, exhaust, boost, ..] = &mut item.knobs[..] {
                    (*intake, *exhaust, *boost) =
                        (parts.intake_timing, parts.exhaust_timing, parts.boost);
                }
            }
            Kind::Ecu if item.knobs.len() == 4 => {
                item.knobs = parts.carburettor.knobs().to_vec();
            }
            // Pistons the block's size.
            Kind::EnginePart(_) if item.def(catalogue).bores => item.variant = parts.bore,
            Kind::Body(Panel::RearSpoiler)
                if matches!(
                    item.def(catalogue).does,
                    Does::Body(Aero { wing: true, .. })
                ) =>
            {
                set_knob(catalogue, item, build.wing)
            }
            _ => {}
        }
        Ok(())
    }

    /// Settles every slot of `holder` and what's below it. `rear`: the engine sits in an
    /// engine subframe (the car's own engine and gearbox slots stay empty). `fresh`: the
    /// holder is new (or a trim's), so its empty required slots are filled; an old one's
    /// stay empty.
    fn walk(&mut self, holder: &mut Item, rear: bool, fresh: bool) -> Result<(), Unfit> {
        let catalogue = self.catalogue;
        let paint = self.build.paint;
        let holder_def = holder.def;
        let slots = catalogue.defs[holder_def].slots.clone();
        let car = catalogue.defs[holder_def].kind == Kind::Chassis;
        // The turbo on every mount of a manifold (the same items if they're the same), or
        // on none.
        if catalogue.defs[holder_def].kind == Kind::Manifold {
            let turbo = (catalogue.slots.iter().zip(&self.parts.chosen))
                .position(|(slot, &part)| slot.mounted && Some(part) != slot.none);
            let mut mounted = false;
            for (slot, place) in slots.iter().zip(&mut holder.slots) {
                if slot.kind != Kind::Turbo {
                    continue;
                }
                mounted = true;
                let def = match turbo {
                    Some(t) => {
                        let does = Does::EnginePart {
                            slot: t,
                            part: self.parts.chosen[t],
                        };
                        Some(
                            find(catalogue, slot, &does)
                                .ok_or_else(|| Unfit(format!("no part doing {does:?}")))?,
                        )
                    }
                    None => None,
                };
                *place = match def {
                    Some(d) if place.as_ref().is_some_and(|old| old.def == d) => place.take(),
                    Some(d) => Some(Item::new(catalogue, d, paint)),
                    None => None,
                };
            }
            if turbo.is_some() && !mounted {
                return Err(Unfit(format!(
                    "the {} has no mounts for a turbo",
                    catalogue.defs[holder_def].name.to_lowercase()
                )));
            }
        }
        for (s, slot) in slots.iter().enumerate() {
            if car && rear && matches!(slot.kind, Kind::LongBlock | Kind::Gearbox) {
                continue;
            }
            let place = &mut holder.slots[s];
            // The gearbox's own differential and centre coupling: kept (into another
            // gearbox too), else the slot's stock ones.
            let does = match slot.kind {
                Kind::Differential | Kind::Centre
                    if catalogue.defs[holder_def].kind == Kind::Gearbox =>
                {
                    let kept = (self.kept.iter())
                        .find(|(k, d)| *k == slot.kind && slot.takes(&catalogue.defs[*d]))
                        .map(|(_, d)| *d);
                    let stock = (slot.stock.as_ref()).and_then(|id| by_id(catalogue, id));
                    let made = (place.as_ref().map(|item| item.def))
                        .or(kept)
                        .or(stock)
                        .ok_or_else(|| Unfit(format!("no stock part for the {}", slot.name)))?;
                    Some(catalogue.defs[made].does.clone())
                }
                kind => {
                    let n = match kind {
                        Kind::Knuckle if car => {
                            self.corner = self.count(kind);
                            self.corner
                        }
                        Kind::Damper | Kind::AntiRollBar => self.count(kind),
                        _ => 0,
                    };
                    match self.does(kind, n) {
                        Some(does) => Some(does),
                        // Not the build's business: what's there stays, set as it says.
                        None => {
                            if kind == Kind::Manifold && self.parts.header == Header::Open {
                                *place = None;
                            }
                            if let Some(item) = place.as_mut() {
                                self.set(item, kind, n)?;
                                self.walk(item, false, fresh)?;
                            }
                            continue;
                        }
                    }
                }
            };
            let Some(does) = does else { continue };
            // Empty slots of a new part are filled where it needs a part (and a gearbox's
            // coupling).
            if place.is_none() && !(fresh && (slot.required || slot.kind == Kind::Centre)) {
                continue;
            }
            let n = (self.counts.iter())
                .find(|(k, _)| *k == slot.kind)
                .map_or(0, |(_, n)| n.saturating_sub(1));
            let def = match self.block {
                Some(block) => find_in_block(catalogue, slot, &does, block),
                None => find(catalogue, slot, &does),
            };
            // (An engine of another family takes no clutch of the build's: one that goes on it and
            // on the gearbox.)
            let gearbox = &catalogue.gearboxes[self.build.gearbox];
            let (def, does) = match (slot.kind, def) {
                (Kind::Clutch, None) => {
                    let other = clutch_for(catalogue, slot, gearbox);
                    (
                        other,
                        other.map_or(does, |d| catalogue.defs[d].does.clone()),
                    )
                }
                (_, def) => (def, does),
            };
            let def = def.ok_or_else(|| Unfit(format!("no part doing {does:?}")))?;
            let made_for_block = |old: &Item| {
                (self.block)
                    .is_none_or(|block| made_for_block(catalogue, &catalogue.defs[old.def], block))
            };
            // The gearbox coming out leaves its differential and coupling for the new one.
            if slot.kind == Kind::Gearbox
                && let Some(old) = place.as_ref()
            {
                for kind in [Kind::Differential, Kind::Centre] {
                    if let Some(item) = old.fitted(catalogue, kind).next() {
                        self.kept.retain(|(k, _)| *k != kind);
                        self.kept.push((kind, item.def));
                    }
                }
            }
            let kept = (place.as_ref())
                .is_some_and(|old| catalogue.defs[old.def].does == does && made_for_block(old));
            let mut item = match place.take() {
                Some(old) if kept => old,
                Some(old) => {
                    let mut new = Item::new(catalogue, def, paint);
                    new.variant = old.variant;
                    if new.knobs.len() == old.knobs.len() {
                        new.knobs = old.knobs;
                    }
                    // What was on it goes on the new one where it takes it (another
                    // engine of the family keeps its gearbox), to be settled below.
                    let mut left: Vec<Item> = old.slots.into_iter().flatten().collect();
                    let slots = catalogue.defs[def].slots.clone();
                    for (slot, place) in slots.iter().zip(&mut new.slots) {
                        if let Some(at) =
                            (left.iter()).position(|item| slot.takes(item.def(catalogue)))
                        {
                            *place = Some(left.remove(at));
                        }
                    }
                    new
                }
                None => Item::new(catalogue, def, paint),
            };
            self.set(&mut item, slot.kind, n)?;
            self.walk(&mut item, false, fresh || !kept)?;
            holder.slots[s] = Some(item);
        }
        Ok(())
    }
}

/// A clutch (or a converter: its place in `defs`) that goes into `slot` on a flywheel and on
/// `gearbox`'s input shaft, if one is made.
pub fn clutch_for(catalogue: &Catalogue, slot: &SlotDef, gearbox: &Gearbox) -> Option<usize> {
    catalogue.defs.iter().position(|def| {
        slot.takes(def)
            && matches!(def.does, Does::Clutch(k)
                if clutch_misfits(gearbox, &catalogue.clutches[k]).is_none())
    })
}

/// `item`'s first knob, if it has one, set to `value` (within its range).
fn set_knob(catalogue: &Catalogue, item: &mut Item, value: f32) {
    if let (Some(knob), Some(def)) = (
        item.knobs.first_mut(),
        catalogue
            .defs
            .get(item.def)
            .and_then(|def| def.knobs.first()),
    ) {
        *knob = value.clamp(def.low, def.high);
    }
}

/// Every painted part of the tree in `paint`.
pub fn paint_all(item: &mut Item, paint: usize) {
    if item.paint.is_some() {
        item.paint = Some(paint);
    }
    for child in item.slots.iter_mut().flatten() {
        paint_all(child, paint);
    }
}

/// A brake balance valve's knob: how far it moves the balance to the front (a share of the
/// braking) from what the car's parts make it.
pub fn valve_knobs() -> Vec<Knob> {
    let (low, high) = (*BRAKE_BALANCES.start(), *BRAKE_BALANCES.end());
    vec![knob("Brake balance", low, high, 0.0)]
}

/// A wing's knob: its angle of attack (degrees), within `low`..`high`, from `default`.
pub fn wing_knobs(low: f32, high: f32, default: f32) -> Vec<Knob> {
    vec![knob("Wing angle", low, high, default)]
}

/// An upright's knobs: how its wheel is aligned, camber and toe (degrees). What a car's can be set
/// to is its chassis' to say (`CarBuild::camber_range`, `toe_range`); these are the most any's can.
pub fn knuckle_knobs() -> Vec<Knob> {
    vec![knob("Camber", -9.0, 3.0, -1.0), knob("Toe", -2.0, 2.0, 0.0)]
}

/// What a damper's knobs are called: its spring's perch (mm up from where it's delivered), and its
/// clicks (`chassis::CLICKS`, from the valving as made).
pub const PERCH: &str = "Perch";
pub const BUMP: &str = "Bump";
pub const REBOUND: &str = "Rebound";

/// The knobs a damper of this make has: a threaded one's perch, an adjustable one's clicks.
pub fn damper_knobs(made: &springs::Damper) -> Vec<Knob> {
    let mut knobs = Vec::new();
    if let Some(thread) = made.thread {
        knobs.push(knob(PERCH, thread.perch[0], thread.perch[1], 0.0));
    }
    if made.clicks {
        let clicks = crate::chassis::CLICKS;
        knobs.push(knob(BUMP, *clicks.start(), *clicks.end(), 0.0));
        knobs.push(knob(REBOUND, *clicks.start(), *clicks.end(), 0.0));
    }
    knobs
}

/// Camber and caster plates' knob: the caster from the chassis' (degrees). Rubber mounts have none.
pub fn top_mount_knobs(plates: Option<crate::chassis::Plates>) -> Vec<Knob> {
    let made = plates.map(|plates| knob("Caster", plates.caster[0], plates.caster[1], 0.0));
    made.into_iter().collect()
}

/// A tire's knob: its cold pressure.
pub fn tire_knobs() -> Vec<Knob> {
    vec![knob("Pressure", *PRESSURES.start(), *PRESSURES.end(), 2.2)]
}

/// An engine's knobs: the cam gears' timing (intake advanced, exhaust retarded) and the
/// wastegate's spring.
pub fn engine_knobs() -> Vec<Knob> {
    vec![
        knob("Intake cam timing", -10.0, 10.0, 0.0),
        knob("Exhaust cam timing", -10.0, 10.0, 0.0),
        knob("Boost", 0.3, 1.5, 0.6),
    ]
}

/// A carburettor and distributor's knobs (`Carburettor::RANGES`, at the factory's
/// settings): the main jets and the spark's advance.
pub fn carburettor_knobs() -> Vec<Knob> {
    let names = [
        "Main jets",
        "Initial advance",
        "Mechanical advance",
        "Advance all in by",
    ];
    let factory = Carburettor::FACTORY.knobs();
    (names.iter().zip(Carburettor::RANGES).zip(factory))
        .map(|((name, (low, high)), default)| knob(name, low, high, default))
        .collect()
}

pub fn knob(name: &str, low: f32, high: f32, default: f32) -> Knob {
    Knob {
        name: name.into(),
        low,
        high,
        default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::builtin;

    #[test]
    fn the_trim_is_the_factory_car() {
        let catalogue = builtin();
        let trim = crate::catalogue::trim(&catalogue, "vireo.1-6");
        let (build, parts) = trim.car.resolve(&catalogue).expect("a car");
        assert_eq!(build, CarBuild::factory(crate::catalogue::car("Vireo")));
        // (On the bench it has the bench's exhaust, in the car the car's.)
        let exhaust = parts.exhaust.as_ref().expect("an exhaust");
        assert!(
            exhaust.gaps.is_empty() && exhaust.open == 0.0,
            "{exhaust:?}"
        );
        let mut bench = Parts {
            exhaust: None,
            intake: None,
            cooling: None,
            fuel_pump: None,
            ..parts
        };
        // (As its radiator is the car's, not one of the engine's own.)
        assert_ne!(bench.chosen[RADIATOR], 0);
        bench.chosen[RADIATOR] = 0;
        assert_eq!(bench, build.factory_engine(0));
    }

    #[test]
    fn the_trims_differ_in_more_than_the_engine() {
        let catalogue = builtin();
        let ids: Vec<&str> = catalogue.trims.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "vireo.1-6",
                "vireo.2-0",
                "vireo.1-6r",
                "vireo.1-6-tx",
                "merrow.r80",
                "tessel.2-0",
                "tessel.2-0r",
                "aldine.2-0",
                "aldine.2-4",
                "bothy.2-4",
                "bothy.2-4-awd",
                "harlow.2-3t",
                "harlow.5-0",
                "harlow.2-3t-auto",
                "harlow.5-0-auto",
                "harlow.5-0-drift",
                "corwin.4-7",
                "corwin.4-7-auto",
                "skerry.2-0",
                "skerry.2-0s",
                "linnet.1-6",
                "pipit.1-5",
                "pipit.1-6-r4",
                "shrike.3-6",
                "shrike.4-0-r",
                "shrike.3-7-tt",
                "shrike.3-6-manual",
            ]
        );
        let rims = |car: &Item| -> Vec<String> {
            (car.find_all(&catalogue, Kind::Wheel).into_iter())
                .flat_map(|wheel| wheel.fitted(&catalogue, Kind::Rim))
                .map(|rim| rim.def(&catalogue).id.clone())
                .collect()
        };
        let spoiler = |car: &Item| {
            (car.find_all(&catalogue, Kind::Body(Panel::RearSpoiler))
                .into_iter())
            .next()
            .is_some()
        };
        let [base, sport] = ["vireo.1-6", "vireo.2-0"].map(crate::car::CarSetup::named);
        assert_eq!(rims(&base.car), ["vireo.rim.steel"; 4]);
        assert_eq!(rims(&sport.car), ["vireo.rim.alloy"; 4]);
        assert!(!spoiler(&base.car) && spoiler(&sport.car));
        let lsd = crate::physics::drivetrain::Differential::LIMITED_SLIP;
        assert!(base.engine.differentials[0] != lsd && sport.engine.differentials[0] == lsd);
        assert_eq!(sport.build.wheels[0].rim.diameter, 15);
        assert_eq!(sport.engine.parts.hardware().name, "B20 2.0 SOHC four");
        // A shop's change keeps the steel rims steel (a clutch the factory doesn't fit:
        // hardware the catalogue has no part for, made for the test).
        let base = crate::car::CarSetup::factory_in(&crate::catalogue::with_every_variant(), 0, 0);
        let mut build = base.build.clone();
        build.clutch = crate::catalogue::clutch("b-series-sport");
        let parts = base.engine.parts.clone();
        let changed = base.changed(build, parts, base.engine.build.clone());
        let catalogue = &changed.build.catalogue;
        let rims: Vec<&str> = (changed.car.find_all(catalogue, Kind::Wheel).into_iter())
            .flat_map(|wheel| wheel.fitted(catalogue, Kind::Rim))
            .map(|rim| rim.def(catalogue).id.as_str())
            .collect();
        assert_eq!(rims, ["vireo.rim.steel"; 4]);
    }

    #[test]
    fn the_roadster_is_its_trim() {
        let catalogue = builtin();
        let trim = (catalogue.trims.iter())
            .find(|trim| trim.id == "merrow.r80")
            .expect("the roadster's trim");
        let (build, parts) = trim.car.resolve(&catalogue).expect("a car");
        assert_eq!(parts.hardware().name, "R80 8.0 V10");
        assert_ne!(build.wheels[0].tire, build.wheels[1].tire);
        let line = driveline(&catalogue, &trim.car);
        assert_eq!(line.drive, Drive::Rear);
        assert_eq!(line.differentials[1], Differential::LIMITED_SLIP);
        assert_eq!(line.problem, None);
        assert_eq!(
            assemble(&catalogue, None, &build, &parts).as_ref(),
            Ok(&trim.car)
        );
        // Two seats and a boot lid; its engine is sold whole.
        let slots = &trim.car.def(&catalogue).slots;
        assert!(
            slots
                .iter()
                .all(|slot| slot.kind != Kind::Seat(Seat::RearBench))
        );
        assert!(slots.iter().any(|slot| slot.name == "Boot lid"));
        assert!(catalogue.assemblies.iter().any(|a| a.id == "engine.r80"));
        // The hatch's transverse gearboxes aren't made for it, only the inline ones.
        let mut fitting: Vec<&str> = (catalogue.defs.iter())
            .filter(|def| def.kind == Kind::Gearbox && slots.iter().any(|s| s.takes(def)))
            .map(|def| def.id.as_str())
            .collect();
        fitting.sort_unstable();
        assert_eq!(
            fitting,
            [
                "gearbox.10-speed-automatic-inline-h-d-pattern",
                "gearbox.3-speed-automatic-inline-f-pattern",
                "gearbox.4-speed-inline-f-pattern",
                "gearbox.5-speed-inline-n-pattern",
                "gearbox.6-speed-heavy-duty-inline",
                "gearbox.6-speed-inline-h-d-pattern",
            ]
        );
    }

    #[test]
    fn a_car_assembled_from_what_it_resolves_to_is_the_same() {
        let catalogue = builtin();
        let car = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let (build, parts) = car.resolve(&catalogue).unwrap();
        assert_eq!(
            assemble(&catalogue, Some(car), &build, &parts).as_ref(),
            Ok(car)
        );
        assert_eq!(assemble(&catalogue, None, &build, &parts).as_ref(), Ok(car));
    }

    /// A factory turbo engine (the D23T) goes into a tree as the factory builds it: its
    /// turbo on the manifold's mount, the large intercooler in the car, the wastegate's
    /// boost on the block; and comes back out the factory's. (In the roadster with the D
    /// series' gearbox in place of its own: the D23T's own car comes later.)
    #[test]
    fn a_factory_turbo_engine_goes_into_the_tree_whole() {
        // (The factory makes no such mounts: the tests' own.)
        let catalogue = crate::catalogue::with_every_variant();
        let trim = (catalogue.trims.iter())
            .find(|trim| trim.id == "merrow.r80")
            .unwrap();
        let (mut build, _) = trim.car.resolve(&catalogue).unwrap();
        build.gearbox = (catalogue.gearboxes.iter())
            .position(|g| g.name == "6-speed (inline, H/D pattern)")
            .unwrap();
        let parts = Parts::factory_in(&catalogue, "D23T").unwrap();
        assert!(parts.is_factory() && parts.has_turbo());
        let parts = build.install(parts).unwrap();
        let mut car = trim.car.clone();
        let front = find_mut(&catalogue, &mut car, Kind::FrontSubframe).unwrap();
        let mounts = by_id(&catalogue, "merrow.engine-mounts.d-series")
            .expect("mounts of the D series' own");
        front.slots[0] = Some(Item::new(&catalogue, mounts, 0));
        let car = assemble(&catalogue, Some(&car), &build, &parts).unwrap();
        let (_, back) = car.resolve(&catalogue).unwrap();
        assert!(back.is_factory(), "{back:?}");
        // (The car's own exhaust doesn't meet its outlet.)
        assert_eq!(back.exhaust.as_ref().unwrap().open, 1.0);
        let bench = Parts {
            exhaust: None,
            intake: None,
            cooling: None,
            fuel_pump: None,
            ..back
        };
        assert_eq!(bench.hardware(), parts.hardware());
        let ids: Vec<&str> = (car.all().into_iter())
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert_eq!(drivetrain_misfit(&catalogue, &car), None);
        for id in [
            "d-series.block.d23t",
            "gearbox.6-speed-inline-h-d-pattern",
            "d-series.exhaust-manifold.cast-turbo",
            "turbo.53-mm",
            "intercooler.front-600x150x60",
        ] {
            assert!(ids.contains(&id), "{id} in {ids:?}");
        }
    }

    #[test]
    fn changes_go_into_the_tree() {
        let catalogue = crate::catalogue::with_every_variant();
        let car = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let (mut build, mut parts) = car.resolve(&catalogue).unwrap();
        build.clutch = crate::catalogue::clutch("b-series-race");
        build.camber = [-2.0, -1.5];
        build.wheels[1].compound = 3;
        build.bars[0].diameter = 22;
        build.bars[1].diameter = 20;
        build.paint = 2;
        parts.fit_turbo(2);
        parts.manifold = parts.turbo_manifold().unwrap();
        parts.boost = 0.9;
        parts.ecu = (catalogue.ecus.iter())
            .position(|ecu| ecu.id == "ecu.programmable-4")
            .unwrap();
        let mut parts = build.install(parts).unwrap();
        let changed = assemble(&catalogue, Some(car), &build, &parts).unwrap();
        let (built, mut made) = changed.resolve(&catalogue).unwrap();
        // (The 1.6's front pipe doesn't go onto the turbo.)
        let after = made.exhaust.take().unwrap();
        assert!(after.open == 1.0 && after.gaps[0].after.is_none());
        parts.exhaust = None;
        // (Nor does its inlet pipe, and there are no charge pipes.)
        let breath = made.intake.take().unwrap();
        assert!(breath.bay == 1.0 && !breath.charge.unwrap().whole);
        parts.intake = None;
        assert!(made.cooling.take().is_some());
        parts.cooling = None;
        assert!(made.fuel_pump.take().is_some());
        parts.fuel_pump = None;
        assert_eq!((built, made), (build, parts));
        // Every painted part has the new paint.
        let painted: Vec<_> = (changed.all().into_iter())
            .filter_map(|item| item.paint)
            .collect();
        assert!(painted.len() > 10 && painted.iter().all(|&p| p == 2));
        // The parts not changed are the same items.
        let seats = |car: &Item| car.fitted(&catalogue, Kind::Seat(Seat::Front)).count();
        assert_eq!(seats(&changed), 2);
    }

    /// Every chassis has the gadgets' slots, empty on a factory car; what's fitted is what
    /// `Gadgets::of` finds, the tire sensors by corner.
    #[test]
    fn gadgets_are_found_in_their_slots() {
        let catalogue = builtin();
        for trim in &catalogue.trims {
            assert_eq!(Gadgets::of(&catalogue, &trim.car), Gadgets::default());
        }
        let mut car = crate::catalogue::trim(&catalogue, "vireo.1-6").car.clone();
        let slots = car.def(&catalogue).slots.clone();
        let def = |id: &str| by_id(&catalogue, id).unwrap();
        let mut sensors = 0;
        for (slot, place) in slots.iter().zip(&mut car.slots) {
            let id = match slot.kind {
                // The front left and rear right only.
                Kind::Gadget(Gadget::TireSensor) => {
                    sensors += 1;
                    if sensors % 3 != 1 {
                        continue;
                    }
                    "tire-sensor.infrared"
                }
                Kind::Gadget(Gadget::LambdaGauge) => "gauge.lambda",
                Kind::Gadget(Gadget::Laptop) => "laptop.tuning",
                Kind::Gadget(Gadget::EgtGauge) => "gauge.egt",
                _ => continue,
            };
            assert!(slot.takes(&catalogue.defs[def(id)]));
            *place = Some(Item::new(&catalogue, def(id), 0));
        }
        let gadgets = Gadgets::of(&catalogue, &car);
        assert_eq!(gadgets.tire_sensors, [true, false, false, true]);
        assert!(gadgets.lambda_gauge && gadgets.laptop && gadgets.egt_gauge);
        assert!(!gadgets.tire_gauge && !gadgets.knock_light && !gadgets.boost_gauge);
    }
}
