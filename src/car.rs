//! Car setups, spawning and driver input.

use crate::maths;
use bevy::prelude::*;

use crate::catalogue::{Catalogue, Shared};
use crate::chassis::{CarBuild, Chassis, DAMPER_CLICK};
use crate::input::WheelInput;
use crate::items::{Aero, Does, Item, Kind, Panel, Seat};
use crate::net::wire::{Reader, Wire, decode, encode};
use crate::physics::Ambient;
use crate::physics::brakes::Brake;
use crate::physics::collision::Obb;
use crate::physics::drivetrain::{Coupler, Drivetrain, EngineSetup, REVERSE_SPEED};
use crate::physics::engine::EngineBuild;
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::parts::{Fitted, Header, Parts};
use crate::physics::fuel::{self, Fuel, Grade, Tank};
use crate::physics::rigid_body::RigidBody;
use crate::physics::springs;
use crate::physics::suspension::{ArmGeometry, AxleSetup, Corner, Valving};
use crate::physics::tire::TireParams;

use crate::storage::Folder;
use crate::terrain::Terrain;
use crate::wheels::{HUB_INERTIA, Wheel};

/// What a shop puts into a tank where there was none (L).
const SHOP_FUEL: f32 = 5.0;
/// A tank with less than this in it (L) leaves a car stranded (`Car::stranded`).
pub const STRANDED_LITRES: f32 = 0.5;

/// What an axle without a whole brake has (never, in a car read whole).
const NO_BRAKE: Brake = Brake {
    torque: 0.0,
    heat: 1000.0,
    cooling: [10.0, 1.0],
    fade: 600.0,
    span: 200.0,
    left: 0.45,
    life: 1.0,
};

/// Where the seats' masses sit: the front seats and the rear bench this far behind the
/// driver's eyes (m).
const FRONT_SEATS: f32 = 0.05;
const REAR_BENCH: f32 = 0.85;

/// Every car carries a driver of this mass (kg; user's decision), sitting in the driver's
/// seat: kerb masses (the catalogue's, the brochure's) are without.
pub const DRIVER_MASS: f32 = 75.0;
/// How far below the eyes a seated driver's centre of mass is (m).
const DRIVER_BELOW_EYES: f32 = 0.5;

/// Where the driver's mass sits in `chassis`' design frame (on the ground midway between
/// the axles): where the front seats are along the car, under the eyes across it.
pub fn driver_place(chassis: &Chassis) -> Vec3 {
    let [eye_x, eye_y, eye_left] = chassis.eye;
    let z = chassis.body.z(eye_x + FRONT_SEATS, &chassis.wheels());
    Vec3::new(-eye_left, eye_y - DRIVER_BELOW_EYES, z)
}

/// The ground effect's downforce can fall to this share of what it is at the design ride
/// height (the body high, or in the air) and grow to this (lower, it stalls).
const GROUND_LEAST: f32 = 0.2;
const GROUND_MOST: f32 = 1.8;

/// Everything the simulation needs to know about a car, worked out from what it's built
/// of: a chassis and what's fitted to it (`build`), and an engine.
#[derive(Clone, Debug)]
pub struct CarSetup {
    pub name: String,
    pub color: Color,
    /// What the car is built of, apart from the engine (see `engine.parts`).
    pub build: CarBuild,
    /// The parts it's built of, as items (`build` and `engine.parts` are what they
    /// resolve to, see `items`).
    pub car: Item,
    /// Sprung mass without fuel or driver (kg), and its principal moments of inertia
    /// (kg·m²), about its centre: the chassis frame's origin, on the centre line.
    pub sprung_mass: f32,
    pub inertia: Vec3,
    /// Where the driver (`DRIVER_MASS`) sits in the chassis frame: off the centre line, so
    /// the car's centre of mass is too.
    pub driver_at: Vec3,
    /// The fuel tank, and where its centre is in the chassis frame.
    pub tank: Tank,
    pub tank_at: Vec3,
    /// Axle positions along the chassis z axis (forward is -z), from the centre of mass.
    pub front_z: f32,
    pub rear_z: f32,
    /// The track front and rear (m): the chassis', wider by what the subframes add
    /// (`items::track`).
    pub track: [f32; 2],
    /// Each axle as its parts make it (the first corner's that has each, see
    /// `Item::resolve`), and each corner (`items::CORNERS`' order) as the simulation steps
    /// it: its axle's, less what it lacks (no wheel, a bare rim, no spring, damper or
    /// brake).
    pub front: AxleSetup,
    pub rear: AxleSetup,
    pub corners: [AxleSetup; 4],
    /// The steering's angle at full lock (rad): a bicycle's front wheel's, on the front
    /// axle's middle; each wheel's is that split by `ackermann` (`steering::wheel_steer`).
    pub max_steer: f32,
    /// The steering's Ackermann (a share: 1 the front wheels' axes meet on the rear
    /// axle's line, 0 parallel), the chassis' as the knuckles make it.
    pub ackermann: f32,
    /// Engine, clutch, gearbox and differentials.
    pub engine: EngineSetup,
    /// Total brake torque, the front axle's share of it, and handbrake torque per rear wheel.
    pub brake_torque: f32,
    pub brake_bias: f32,
    /// The brakes' parts front and rear (their heat, fade and wear).
    pub brakes: [Brake; 2],
    pub handbrake_torque: f32,
    /// Drag coefficient times frontal area (m²).
    pub drag_area: f32,
    /// Downforce coefficient times area (m²) over the front and the rear axle, with the
    /// body at its design ride height.
    pub downforce_area: [f32; 2],
    /// Of that, what comes from the ground effect (splitter, skirts, diffuser), and how
    /// much it grows per metre the body comes nearer the ground at the axle (m²/m): see
    /// `downforce`.
    pub ground_area: [f32; 2],
    pub ground_effect: [f32; 2],
    /// Where the body's design frame (its origin on the ground, midway between the
    /// axles) is in the chassis frame, whose origin is the centre of mass.
    pub body_offset: Vec3,
    /// The driver's eyes in the chassis frame.
    pub eye: Vec3,
    /// Where the seat and how it's set have them from there (`adjust::eyes_moved`; the dash and what's
    /// on it stay by `eye`).
    pub eyes_moved: Vec3,
    /// The box around the body (and the wheels, where they stand out), in the chassis
    /// frame: what hits the ground, houses, trees and other cars.
    pub hull: Obb,
    /// The loose parts it carries (see `cargo`), and each one's mass where it lies in the
    /// chassis frame.
    pub cargo: Vec<Item>,
    pub cargo_load: Vec<(f32, Vec3)>,
}

/// A group of parts hung on a car's shell whose masses count together (see `hung`), in
/// the order they're added up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Hung {
    RearSubframe,
    FrontShafts,
    /// The prop shaft with a welded floor tunnel.
    Prop,
    FrontSubframe,
    /// The engine mounts, wherever they hang.
    Mounts,
    /// The part in the shell's slot of this place, with what's in it.
    Slot(usize),
}

/// The masses of the parts hung on a car's shell (`car`, a car's tree), by group (see
/// `Hung`), each part with what's in it: the subframes, shafts and engine mounts, and
/// each other slot of the shell's (body panels with their add-ons, springs, dampers,
/// anti-roll bars, flares, the exhaust from the catalyst back, cooling, the ECU,
/// gadgets). Counted elsewhere: seats, knuckles (with the brakes and wheels), and the engine and
/// gearbox (`Family::built_mass`, the gearbox's own mass), with the intercooler where
/// the engine's mass already has it (a supercharger's) and the charge pipes. An absent part ("None") weighs
/// nothing. A group nothing of which is fitted isn't there.
fn hung(catalogue: &Catalogue, car: &Item) -> std::collections::BTreeMap<Hung, f32> {
    fn tree(catalogue: &Catalogue, item: &Item) -> f32 {
        let def = item.def(catalogue);
        if def.absent {
            return 0.0;
        }
        let inside: f32 = (def.slots.iter().zip(&item.slots))
            .filter(|(slot, _)| {
                !matches!(
                    slot.kind,
                    Kind::EngineMounts | Kind::LongBlock | Kind::Gearbox
                )
            })
            .filter_map(|(_, item)| item.as_ref())
            .map(|item| tree(catalogue, item))
            .sum();
        item.shape.as_ref().map_or(def.mass, |shape| shape.mass()) + inside
    }
    // A supercharger's intercooler is in the engine's mass (`Family::built_mass`).
    let charger =
        (catalogue.slots.iter()).position(|slot| slot.name == crate::catalogue::SUPERCHARGER_SLOT);
    let charged = charger.is_some_and(|slot| {
        (car.find_all(catalogue, Kind::EnginePart(slot)).iter())
            .any(|item| !item.def(catalogue).absent)
    });
    let mut groups = std::collections::BTreeMap::new();
    let slots = &car.def(catalogue).slots;
    for (place, (slot, item)) in slots.iter().zip(&car.slots).enumerate() {
        let group = match slot.kind {
            Kind::Seat(_) | Kind::Knuckle | Kind::Gearbox => continue,
            Kind::EnginePart(crate::catalogue::INTERCOOLER) if charged => continue,
            // (So are the pipes between a compressor and the throttle, of any engine with one.)
            Kind::Piping(stage) if stage.charged() => continue,
            Kind::RearSubframe => Hung::RearSubframe,
            Kind::DriveShafts => Hung::FrontShafts,
            Kind::PropShaft | Kind::Tunnel => Hung::Prop,
            Kind::FrontSubframe => Hung::FrontSubframe,
            _ => Hung::Slot(place),
        };
        if let Some(item) = item {
            *groups.entry(group).or_insert(0.0) += tree(catalogue, item);
        }
    }
    // Front drive shafts moved into an engine subframe count with it at the rear, but
    // they're still the car's: as fitted, with nothing at the front.
    let moved = crate::items::engine_subframe(catalogue, car).is_some_and(|(_, subframe, _)| {
        subframe
            .fitted(catalogue, Kind::DriveShafts)
            .next()
            .is_some()
    });
    if moved {
        groups.entry(Hung::FrontShafts).or_insert(0.0);
    }
    let mounts = car.find_all(catalogue, Kind::EngineMounts);
    if !mounts.is_empty() {
        let mass = mounts.into_iter().map(|item| tree(catalogue, item)).sum();
        groups.insert(Hung::Mounts, mass);
    }
    groups
}

/// Where a group of parts hung on the shell of `build`'s car sits, behind the front axle
/// (m): the rear subframe and rear flares at the rear axle, front drive shafts, the front
/// subframe and the fenders at the front axle, the prop shaft, side skirts and the exhaust
/// from the catalyst back halfway along, engine mounts and the air filter where the engine is; the front
/// bumper and cooling at the nose, the bonnet over the shell's own engine bay (a rear-engined car's front lid at the front axle), doors,
/// mirrors, the ECU and gadgets at the front seats, the horn at the nose, the brakes' master
/// cylinder and booster where they bolt on, rear doors at the rear bench, the lid
/// and a spoiler on the shell halfway from the rear axle to the tail, the rear bumper and
/// diffuser at the tail; springs, dampers and anti-roll bars at their axle (all of it sprung).
fn hung_at(catalogue: &Catalogue, car: &Item, build: &CarBuild, group: Hung) -> f32 {
    let made = build.chassis();
    let body = &made.body;
    let ahead = body.hung_overhang.unwrap_or(body.front_overhang);
    let tail = body.length - ahead;
    match group {
        Hung::RearSubframe => made.wheelbase,
        Hung::FrontShafts | Hung::FrontSubframe => 0.0,
        Hung::Prop => made.wheelbase / 2.0,
        Hung::Mounts => build.bay().engine_at,
        Hung::Slot(place) => {
            let slots = &car.def(catalogue).slots;
            let kind = slots[place].kind;
            // The axle of a corner's or an axle's part: the first ones of a kind front.
            let before = slots[..place]
                .iter()
                .filter(|slot| slot.kind == kind)
                .count();
            let axle = |per_axle: usize| [0.0, made.wheelbase][(before / per_axle).min(1)];
            match kind {
                Kind::Spring | Kind::Damper => axle(2),
                // A rear transaxle's front axle drive.
                Kind::AxleDrive => 0.0,
                Kind::AntiRollBar => axle(1),
                Kind::TopMounts => 0.0,
                Kind::Flares => made.wheelbase,
                Kind::MasterCylinder | Kind::Booster | Kind::BrakeValve => made.brakes_at[0],
                Kind::BrakeDucts => axle(1),
                Kind::Piping(stage) if stage.takes_air() => build.bay().engine_at,
                Kind::Piping(_) => made.wheelbase / 2.0,
                Kind::FuelTank => made.tank.at,
                // Cooling (in the car).
                Kind::EnginePart(s) => {
                    match catalogue.slots.get(s).map(|slot| slot.name.as_str()) {
                        Some("Radiator" | "Intercooler" | "Diverter valve") => -ahead,
                        _ => made.wheelbase / 2.0,
                    }
                }
                Kind::Ecu | Kind::Gadget(_) | Kind::Cluster => seat_at(made, Seat::Front),
                Kind::Horn => -ahead,
                Kind::Body(panel) => match panel {
                    Panel::FrontBumper | Panel::FrontLip => -ahead,
                    // A rear-engined car's front lid is over its front trunk, about the
                    // front axle.
                    Panel::Bonnet if made.bay.engine_at > made.wheelbase => 0.0,
                    Panel::Bonnet => made.bay.engine_at,
                    Panel::Fender => 0.0,
                    Panel::Door | Panel::Mirror => seat_at(made, Seat::Front),
                    Panel::RearDoor => seat_at(made, Seat::RearBench),
                    Panel::SideSkirt => made.wheelbase / 2.0,
                    Panel::Hatch | Panel::RearSpoiler => (made.wheelbase + tail) / 2.0,
                    Panel::RearBumper | Panel::Diffuser => tail,
                    Panel::Canards => -ahead,
                    // (On the shell: a rear one.)
                    Panel::Flare => made.wheelbase,
                },
                _ => made.mass_at,
            }
        }
    }
}

/// Where a seat's mass sits in `chassis`, behind the front axle (m).
fn seat_at(chassis: &Chassis, seat: Seat) -> f32 {
    let behind_eyes = match seat {
        Seat::Front | Seat::Shell => FRONT_SEATS,
        Seat::RearBench => REAR_BENCH,
    };
    chassis.eye[0] + behind_eyes - chassis.body.front_overhang
}

/// The masses of the parts hung on `car`'s shell (a car's tree of `build`'s chassis; see
/// `hung`): what the body carries, and the rest where it is. The body is the shell (the
/// chassis' mass) and, for each group fitted, as much as the factory's group weighs (its
/// base trim's, `items::factory_car`): where the shell's mass is and in its box, as the
/// chassis' figures are for the whole stock car. What a group weighs more or less than the factory's counts
/// at its place (`hung_at`); a centre coupling at the gearbox. A group not fitted counts
/// nothing.
fn hung_masses(catalogue: &Catalogue, car: &Item, build: &CarBuild) -> (f32, Vec<(f32, f32)>) {
    let chassis = build.chassis;
    let made = &catalogue.chassis[chassis];
    let factory = crate::items::factory_car(catalogue, chassis)
        .map(|factory| hung(catalogue, factory))
        .unwrap_or_default();
    let mut body = made.mass;
    let mut masses = Vec::new();
    let mut shell = Vec::new();
    for (group, fitted) in hung(catalogue, car) {
        let factory = factory.get(&group).copied().unwrap_or(0.0);
        body += factory;
        let mass = (fitted - factory, hung_at(catalogue, car, build, group));
        // (The shell's own slots last: the masses add up in this order, another one gives other
        // bits.)
        match group {
            Hung::Slot(_) => shell.push(mass),
            _ => masses.push(mass),
        }
    }
    masses.push((centre_mass(catalogue, car), build.bay().gearbox_at));
    masses.extend(shell);
    masses.retain(|(mass, _)| *mass != 0.0);
    (body, masses)
}

/// What the engine and the gearbox (its differential in it, a centre coupling not:
/// `centre_mass`) of `car` weigh, a car's tree that `build` and `parts` say, its engine's
/// hardware `hardware`. They count only when fitted: a whole engine as built, one lacking a
/// part it needs by what's fitted to its block (`lacking_mass`).
fn drivetrain_masses(
    catalogue: &Catalogue,
    car: &Item,
    build: &CarBuild,
    parts: &Parts,
    hardware: &EngineHardware,
) -> [f32; 2] {
    let holder = crate::items::powertrain(catalogue, car);
    let built = parts.family().built_mass(hardware);
    let engine = match parts.fitted {
        // (Its exhaust manifold's in it: without one it weighs that less, with one made for it
        // that one's.)
        Fitted::Whole if parts.header != Header::Bought => {
            let own = Does::Manifold {
                family: parts.family,
                manifold: parts.manifold,
            };
            let manifold = catalogue.defs.iter().find(|def| def.does == own);
            let made = holder.find(catalogue, Kind::Manifold);
            built - manifold.map_or(0.0, |def| def.mass)
                + made.map_or(0.0, |made| made.mass(catalogue))
        }
        Fitted::Whole => built,
        Fitted::Lacking => (holder.find(catalogue, Kind::LongBlock))
            .map_or(0.0, |block| lacking_mass(catalogue, block, built)),
        Fitted::Absent => 0.0,
    };
    let gearbox = match holder.find(catalogue, Kind::Gearbox) {
        Some(item) => (item.fitted(catalogue, Kind::Differential))
            .fold(build.gearbox().mass, |mass, inside| {
                mass + inside.def(catalogue).mass
            }),
        None => 0.0,
    };
    [engine, gearbox]
}

/// What the centre coupling in `car`'s gearbox weighs (none: 0).
fn centre_mass(catalogue: &Catalogue, car: &Item) -> f32 {
    (crate::items::powertrain(catalogue, car).find(catalogue, Kind::Gearbox))
        .into_iter()
        .flat_map(|gearbox| gearbox.fitted(catalogue, Kind::Centre))
        .map(|centre| centre.def(catalogue).mass)
        .sum()
}

/// The seats fitted in `car` and what each weighs (a bracket with the seat on it).
fn seat_masses<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
) -> impl Iterator<Item = (Seat, f32)> + 'a {
    let slots = &car.def(catalogue).slots;
    slots.iter().zip(&car.slots).filter_map(|(slot, item)| {
        let (Kind::Seat(seat), Some(item)) = (slot.kind, item) else {
            return None;
        };
        let mass = item.all().iter().map(|part| part.def(catalogue).mass).sum();
        Some((seat, mass))
    })
}

/// What an engine lacking a part it needs weighs, its long block `block` with what's on
/// it: as much of what the engine weighs whole (`built`, `Family::built_mass`) as its
/// parts weigh of the factory's engine's (its version's assembly, `engine.<code>`), at
/// most all of it (the parts' own masses are placeholders); without an assembly, its
/// parts' masses.
fn lacking_mass(catalogue: &Catalogue, block: &Item, built: f32) -> f32 {
    let parts = engine_tree_mass(catalogue, block);
    let factory = (catalogue.assemblies.iter())
        .find(|assembly| assembly.item.def == block.def)
        .map(|assembly| engine_tree_mass(catalogue, &assembly.item));
    match factory {
        Some(factory) if factory > 0.0 => built * (parts / factory).min(1.0),
        _ => parts,
    }
}

/// What a long block (`item`) and what's fitted to it weigh by their own masses, but the
/// gearbox (which counts on its own) and absent parts ("None").
fn engine_tree_mass(catalogue: &Catalogue, item: &Item) -> f32 {
    let def = item.def(catalogue);
    if def.absent {
        return 0.0;
    }
    let inside: f32 = (def.slots.iter().zip(&item.slots))
        .filter(|(slot, _)| slot.kind != Kind::Gearbox)
        .filter_map(|(_, item)| item.as_ref())
        .map(|item| engine_tree_mass(catalogue, item))
        .sum();
    item.shape.as_ref().map_or(def.mass, |shape| shape.mass()) + inside
}

/// What the body of a car of `chassis` as it leaves the factory carries (see
/// `hung_masses`): the shell and the parts hung on it.
fn factory_body(catalogue: &Catalogue, chassis: usize) -> f32 {
    let factory = crate::items::factory_car(catalogue, chassis);
    let groups = factory.map(|car| hung(catalogue, car)).unwrap_or_default();
    (groups.into_values()).fold(catalogue.chassis[chassis].mass, |body, mass| body + mass)
}

/// What a car of `chassis` weighs as it leaves the factory, every part of it, without fuel or
/// anyone in it (kg; `CarSetup::kerb_mass_with` of its base trim). Traffic's cars weigh this.
pub fn factory_mass(catalogue: &Shared, chassis: usize) -> f32 {
    let car = crate::items::factory_car(catalogue, chassis);
    let Some((car, (build, parts))) = car.and_then(|car| Some((car, car.resolve(catalogue).ok()?)))
    else {
        return catalogue.chassis[chassis].mass;
    };
    let [engine, gearbox] = drivetrain_masses(catalogue, car, &build, &parts, &parts.hardware());
    let seats: f32 = seat_masses(catalogue, car).map(|(_, mass)| mass).sum();
    let corners = crate::items::corner_parts(catalogue, car);
    let unsprung = |axle: usize| {
        let corner = &corners[2 * axle];
        catalogue.chassis[chassis].arms[axle]
            + corner.hub_mass(catalogue)
            + catalogue.wheel_mass(&build.wheels[axle])
            + corner.brake_mass(catalogue)
    };
    factory_body(catalogue, chassis)
        + engine
        + gearbox
        + centre_mass(catalogue, car)
        + seats
        + 2.0 * (unsprung(0) + unsprung(1))
}

impl CarSetup {
    /// Knob `n` of the part at `path` set to `value` from the driver's seat (`adjust`): the seat's or
    /// a mirror's, which change what the driver sees and nothing about the car.
    pub fn adjust(&mut self, path: &[u8], n: u8, value: f32) {
        crate::fitting::set_knob_at(&mut self.car, path, n, value);
        self.eyes_moved = crate::adjust::eyes_moved(&self.build.catalogue, &self.car);
    }

    /// The car that `build` and an engine of `parts` (built as `engine`) make. The
    /// engine's and the gearbox's masses sit where the chassis has them, which sets the
    /// balance; springs and dampers are matched to the weight on each axle, and the
    /// brakes' balance to how it shifts forward when braking.
    pub fn new(build: CarBuild, parts: Parts, engine: EngineBuild) -> Self {
        let car = crate::items::assemble(&build.catalogue, None, &build, &parts)
            .expect("every part of a car is in its catalogue");
        Self::with_car(build, parts, engine, car)
    }

    /// The car that `build` and an engine of `parts` (built as `engine`) make, with `car`
    /// the tree they resolve to (see `items`): what `build` doesn't say comes from it (the
    /// seats' masses, the body parts' air).
    pub fn with_car(build: CarBuild, parts: Parts, engine: EngineBuild, car: Item) -> Self {
        let chassis = build.chassis();
        let gearbox = build.gearbox();
        let body = &chassis.body;
        let catalogue = &build.catalogue;
        let [engine_mass, gearbox_mass] =
            drivetrain_masses(catalogue, &car, &build, &parts, &engine.hardware);
        // Masses and where they are behind the front axle: the seats where they sit.
        let seat_at = |seat: Seat| seat_at(chassis, seat);
        // The body (the shell with what it carries of the parts hung under it), the
        // engine and gearbox where their bay is (the chassis' own, at the front, or an
        // engine subframe's).
        let (body_mass, hung) = hung_masses(catalogue, &car, &build);
        let bay = build.bay();
        let mut masses = vec![
            (body_mass, chassis.mass_at),
            (engine_mass, bay.engine_at),
            (gearbox_mass, bay.gearbox_at),
        ];
        masses.extend(seat_masses(catalogue, &car).map(|(seat, mass)| (mass, seat_at(seat))));
        masses.extend(hung);
        let sprung_mass: f32 = masses.iter().map(|(mass, _)| mass).sum();
        let centre = masses.iter().map(|(mass, at)| mass * at).sum::<f32>() / sprung_mass;
        let (front_z, rear_z) = (-centre, chassis.wheelbase - centre);
        // The body as a box (a formula car's out to the wheels: its wings, suspension
        // and sidepods), and each mass's distance from the common centre.
        let track = crate::items::track(catalogue, &car);
        let width = if body.open_wheels {
            (track[0] + track[1]) / 2.0
        } else {
            body.width
        };
        let size = Vec3::new(0.9 * width, 0.7, 0.95 * body.length);
        let spread: f32 = masses
            .iter()
            .map(|(mass, at)| mass * maths::powi(at - centre, 2))
            .sum();
        let inertia = RigidBody::box_inertia(body_mass, size) + Vec3::new(spread, spread, 0.0);

        let tank = chassis.tank;
        let at = |tank: &Tank| Vec3::new(0.0, tank.height - chassis.cg_height, front_z + tank.at);
        let tank_at = at(&tank);
        let body_offset = Vec3::new(0.0, -chassis.cg_height, front_z + chassis.wheelbase / 2.0);
        let lower = crate::adjust::seat_lower(catalogue, &car);
        let driver_at = body_offset + driver_place(chassis) - Vec3::Y * lower;
        // Springs, tires and brakes are matched to the car with half a tank and its driver.
        // (That's `tank`, the one it left the factory with.)
        let fitted_tank = crate::items::fuel_parts(catalogue, &car).0;
        let fitted_tank = fitted_tank.unwrap_or(tank.none());
        let fuel_mass = 0.5 * tank.litres * fuel::DENSITY;
        let laden = sprung_mass + fuel_mass + DRIVER_MASS;
        let front_share = (sprung_mass * rear_z
            + fuel_mass * (rear_z - tank_at.z)
            + DRIVER_MASS * (rear_z - driver_at.z))
            / (laden * chassis.wheelbase);
        let share = |i: usize| {
            if i == 0 {
                front_share
            } else {
                1.0 - front_share
            }
        };
        // What each corner has (see `items::corner_parts`); an axle's figures are its first
        // corner's that has the part (the left one, as the bridge goes).
        let corners = crate::items::corner_parts(catalogue, &car);
        // The brakes front and rear, as the line's pressure works them, and what an axle's weigh.
        let pressures = crate::items::brake_pressures(catalogue, &car);
        let ducts = crate::items::brake_ducts(catalogue, &car);
        let brakes = [0, 1].map(|i| {
            (corners[2 * i..2 * i + 2].iter())
                .find_map(|corner| {
                    let (caliper, disc, pads) = corner.brake(catalogue)?;
                    let brake = Brake::of(&caliper, &disc, &pads, pressures[i], ducts[i]);
                    Some((brake, corner.brake_mass(catalogue)))
                })
                .unwrap_or((NO_BRAKE, 0.0))
        });
        // The knuckles and hubs with the arms' share (the axle's first corner's that has any).
        let hubs = [0, 1].map(|i| {
            let pair = &corners[2 * i..2 * i + 2];
            let hub = (pair.iter()).find(|corner| corner.knuckle.is_some());
            chassis.arms[i] + hub.map_or(0.0, |corner| corner.hub_mass(catalogue))
        });
        let unsprung = |i: usize| hubs[i] + catalogue.wheel_mass(&build.wheels[i]) + brakes[i].1;
        // Where the arms hold the uprights, and how much further out than the factory's the
        // wheels stand on their hubs.
        let arms = crate::items::arms_track(catalogue, &car);
        let further = crate::items::wheels_out(catalogue, &car);
        let linkages = crate::items::linkages(catalogue, &car);
        let axle = |i: usize| {
            let wheel = &build.wheels[i];
            let radius = wheel.tire.radius();
            let share = share(i);
            // The subframe's linkage, moved out to its track and to the wheel's height
            // below the centre of mass. The wheel stands out of it as its hub and offset have
            // it: the steering axis stays, so its scrub radius changes with them.
            let base = ArmGeometry::of(linkages[i]);
            let shift = Vec2::new(arms[i] / 2.0, radius - chassis.cg_height) - base.wheel_center;
            let mut geometry = base.moved(shift);
            geometry.wheel_center.x += further[i];
            geometry.static_camber = build.camber[i].to_radians();
            // The front's steering axis leans back by the chassis' caster, its foot where
            // the axis meets the road `MECHANICAL_TRAIL` ahead of the patch. Caster set
            // otherwise on plates turns the axis about its lower ball joint, which stays
            // put: more caster, more trail (`ArmGeometry::trail`).
            if i == 0 {
                let factory = chassis.caster.to_radians();
                let above_road = geometry.lower_ball.y - (geometry.wheel_center.y - radius);
                geometry.kingpin_z =
                    above_road * maths::tan(factory) - crate::sim::steering::MECHANICAL_TRAIL;
                geometry.caster = (chassis.caster + build.caster).to_radians();
            }
            // The upright pitches about the side view's centre, `side_arm` behind the front
            // axle (ahead of the rear one), up the side angle's line from the patch.
            let (angle, arm) = (chassis.side_angle[i].to_radians(), chassis.side_arm[i]);
            if arm > 0.0 {
                geometry.side_swing = if i == 0 { 1.0 / arm } else { -1.0 / arm };
                geometry.side_centre = geometry.wheel_center.y - radius + arm * maths::tan(angle);
            }
            geometry.toe_gain = chassis.bump_toe[i].to_radians();
            // The bushings' give, per newton (the chassis' per kN), as the fitted ones make it.
            let give = crate::items::bushing_give(catalogue, &car);
            let per_newton = |degrees: f32| give * degrees.to_radians() / 1000.0;
            geometry.compliance_steer = per_newton(chassis.compliance_steer[i]);
            geometry.compliance_camber = per_newton(chassis.compliance_camber[i]);
            geometry.recession = give * chassis.recession[i] / 1e6;
            geometry.recession_steer = per_newton(chassis.recession_steer[i]);
            // Toe-in at the rear keeps the car stable, especially off throttle (the factory's).
            geometry.static_toe = build.toe[i].to_radians();
            let unsprung_mass = unsprung(i);
            // Rolling the body by φ moves one wheel up by track × φ against the other; no
            // bar, nothing.
            let roll_bar = match crate::items::bar_of(catalogue, &car, i) {
                Some(_) => build.bars[i].stiffness().to_degrees() / maths::powi(track[i], 2),
                None => 0.0,
            };
            let mut axle = AxleSetup {
                geometry,
                stands: 0.0,
                spring_rate: 0.0,
                rest_length: 0.0,
                damping: 0.0,
                valving: Valving::LINEAR,
                bumper: 0.0,
                roll_bar,
                unsprung_mass,
                wheel_inertia: catalogue.wheel_inertia(wheel) + HUB_INERTIA * hubs[i],
                tire: TireParams {
                    inflation: build.pressure[i],
                    ..catalogue.tire_params(wheel, laden * share / 2.0 + unsprung_mass)
                },
                contact: true,
                braked: true,
            };
            // The springs and dampers as they're made, and so how high they have the car stand.
            if let Some(on) = crate::items::springing(catalogue, &car, i) {
                let eyes = base.spring_top.y - base.lower_pivot.y;
                let perch = build.perches[i].unwrap_or(0.0);
                axle.spring_rate = on.size.rate;
                axle.rest_length =
                    springs::rest_length(&on.spring, &on.size, &on.damper, perch, eyes);
                axle.damping = on.damping;
                let [bump, rebound] = build.dampers[i].unwrap_or([0.0; 2]);
                axle.valving = Valving {
                    rebound: on.damper.rebound,
                    knee: on.damper.knee,
                    past_knee: on.damper.past_knee,
                    bump_click: maths::powf(DAMPER_CLICK, bump),
                    rebound_click: maths::powf(DAMPER_CLICK, rebound),
                };
                // The bump rubber sits on the damper's shaft.
                axle.bumper = on.damper.bumper / 1000.0;
                axle.stand(laden * share / 2.0);
            }
            axle
        };
        let axles = [axle(0), axle(1)];
        // Each corner: its axle's, less what it lacks. No wheel touches nothing (the body
        // rests on the ground there), a bare rim rolls hard and slippery on its flange; a
        // missing spring, damper or brake does nothing. What isn't there weighs nothing.
        let corner_setups: [AxleSetup; 4] = std::array::from_fn(|n| {
            let (i, parts) = (n / 2, &corners[n]);
            let mut corner = axles[i];
            let hub = chassis.arms[i] + parts.hub_mass(catalogue);
            let brake = parts.brake_mass(catalogue);
            let rolls = parts.rolls(catalogue);
            let (rim, tire) = parts.rim_and_tire(catalogue);
            let (wheel_mass, wheel_inertia) = match rolls {
                crate::items::Rolls::Tire => (
                    catalogue.wheel_mass(&build.wheels[i]),
                    catalogue.wheel_inertia(&build.wheels[i]),
                ),
                _ => {
                    let mass = |kind| {
                        let part = parts.wheel.and_then(|w| w.fitted(catalogue, kind).next());
                        part.map_or(0.0, |part| part.mass(catalogue))
                    };
                    let (rim_mass, tire_mass) = (mass(Kind::Rim), mass(Kind::Tire));
                    let spins = rim.map_or(0.0, |rim| rim.inertia(rim_mass))
                        + tire.map_or(0.0, |tire| tire.inertia() * (tire_mass / tire.mass()));
                    (rim_mass + tire_mass, spins)
                }
            };
            corner.unsprung_mass = hub + wheel_mass + brake;
            corner.wheel_inertia = wheel_inertia + HUB_INERTIA * hub;
            match rolls {
                crate::items::Rolls::Tire => {}
                crate::items::Rolls::Rim(rim) => corner.tire = rim.params(build.rubber(i)),
                crate::items::Rolls::Nothing => corner.contact = false,
            }
            if parts.spring.is_none() {
                corner.spring_rate = 0.0;
            }
            if parts.damper.is_none() {
                corner.damping = 0.0;
            }
            corner.braked = parts.brake(catalogue).is_some();
            corner
        });

        let [a, b, c, d] = corner_setups.map(|corner| corner.unsprung_mass);
        let mass = laden + ((a + b) + (c + d));
        // Each axle's brakes' share of the braking, and moved as a proportioning valve is set.
        let [front, rear] = brakes.map(|(brake, _)| brake.torque);
        let brake_bias =
            (front / (front + rear).max(1.0) + build.brake_balance.unwrap_or(0.0)).clamp(0.3, 0.95);
        let line = crate::items::driveline(catalogue, &car);
        let clutch = &catalogue.clutches[build.clutch].does;
        let (clutch_torque, clutch_takes, clutch_grabs) = match *clutch {
            Coupler::Plates {
                torque,
                facing,
                takes,
                ..
            } => (torque, takes, facing.grabs()),
            Coupler::Packs { torque, takes } => (torque, takes, 1.0),
            // (A converter passes what the gears take.)
            Coupler::Converter { .. } => (gearbox.torque, 500.0, 1.0),
        };
        // The air: each body part's (at its knobs), each piece missing.
        let mut aero = Aero::default();
        let mut ground = [(0.0, 0.0); 2];
        for (_, slot, item) in crate::items::body_parts(catalogue, &car) {
            let Kind::Body(panel) = slot.kind else {
                continue;
            };
            let Some(item) = item else {
                aero.drag += panel.missing_drag();
                continue;
            };
            let def = item.def(catalogue);
            let Does::Body(part) = def.does else {
                // (A bolt-on flare stands in the wind: its own figures say how much.)
                if let (Kind::Body(Panel::Flare), Some(flare)) = (def.kind, &def.addon) {
                    aero.drag += flare.air(chassis.wheelbase).drag;
                }
                continue;
            };
            let part = part.at(&item.knobs);
            aero.drag += part.drag;
            for i in 0..2 {
                aero.downforce[i] += part.downforce[i];
                if part.ground > 0.0 {
                    // Per metre nearer the ground.
                    ground[i].0 += part.downforce[i];
                    ground[i].1 += part.downforce[i] * part.ground * 100.0;
                }
            }
        }
        aero.drag += crate::items::openings_drag(catalogue, &car);
        let [eye_x, eye_y, eye_left] = chassis.eye;
        let wheels = chassis.wheels();
        // Without any front knuckles the factory's lock and Ackermann stand in.
        let steers = crate::items::steering(catalogue, &car).unwrap_or(crate::items::Steers {
            lock: chassis.max_steer,
            ackermann: chassis.ackermann,
        });
        let mut hull = body_box(chassis, track, &build.wheels);
        hull.center += body_offset;
        Self {
            name: chassis.name.clone(),
            color: build.color(),
            sprung_mass,
            inertia,
            driver_at,
            tank: fitted_tank,
            tank_at: at(&fitted_tank),
            front_z,
            rear_z,
            track,
            front: axles[0],
            rear: axles[1],
            corners: corner_setups,
            max_steer: steers.lock,
            ackermann: (steers.ackermann / 100.0).clamp(-1.0, 1.5),
            engine: EngineSetup {
                parts,
                build: engine,
                clutch_torque,
                clutch_takes: clutch_takes * 1000.0,
                clutch_grabs,
                gearbox_torque: gearbox.torque,
                gears: gearbox.gears.clone(),
                reverse: gearbox.reverse,
                final_drive: build.final_drive,
                shift_time: gearbox.shift_time,
                engage_time: gearbox.engage_time,
                dogs: gearbox.dogs,
                automatic: gearbox.automatic(clutch),
                drive: line.drive,
                connected: line.driven,
                differentials: line.differentials,
                centre: line.centre,
                shafts: line.shafts,
                wheel_inertia: {
                    let shares = line.drive.shares();
                    let given: f32 = (0..4)
                        .map(|i| shares[i] * shares[i] / corner_setups[i].wheel_inertia)
                        .sum();
                    1.0 / given
                },
            },
            brake_torque: 2.0 * (front + rear),
            brake_bias,
            brakes: brakes.map(|(brake, _)| brake),
            handbrake_torque: 2.0 * mass,
            drag_area: chassis.drag_area + tire_drag(&build.wheels, &chassis.wheels) + aero.drag,
            downforce_area: [0, 1].map(|i| chassis.downforce_area[i] + aero.downforce[i]),
            ground_area: ground.map(|(area, _)| area),
            ground_effect: ground.map(|(_, effect)| effect),
            body_offset,
            eyes_moved: crate::adjust::eyes_moved(catalogue, &car),
            eye: body_offset + Vec3::new(-eye_left, eye_y, body.z(eye_x, &wheels)),
            hull,
            car,
            build,
            cargo: Vec::new(),
            cargo_load: Vec::new(),
        }
    }

    /// The car carrying `cargo`: as many of them as it has room for, in order (one with no
    /// room is left out; see `cargo::stow`).
    pub fn set_cargo(&mut self, cargo: Vec<Item>) {
        let catalogue = &self.build.catalogue;
        let cargo = crate::cargo::fitting(catalogue, &self.car, cargo);
        let stowed = crate::cargo::stow(catalogue, &self.car, &cargo).unwrap_or_default();
        let masses = crate::cargo::masses(catalogue, &self.car, &cargo, &stowed);
        self.cargo_load = (masses.into_iter())
            .map(|(mass, at)| (mass, self.body_offset + at))
            .collect();
        self.cargo = cargo;
    }

    /// The car that `build` and `parts` (built as `engine`) make out of this one: the parts
    /// they say nothing about (body panels, seats…) stay as they are.
    pub fn changed(&self, build: CarBuild, parts: Parts, engine: EngineBuild) -> Self {
        let car = crate::items::assemble_keeping(&build.catalogue, &self.car, &build, &parts)
            .expect("every part of a car is in its catalogue");
        let mut setup = Self::with_car(build, parts, engine, car);
        setup.set_cargo(self.cargo.clone());
        setup
    }

    /// A chassis of the built-in catalogue as it leaves the factory, with the factory's
    /// engine `option` for it.
    #[cfg(test)]
    pub fn factory(chassis: usize, option: usize) -> Self {
        Self::factory_in(&crate::catalogue::builtin(), chassis, option)
    }

    /// The built-in catalogue's trim `id`, for tests of a certain car.
    #[cfg(test)]
    pub fn named(id: &str) -> Self {
        Self::of_trim(&crate::catalogue::builtin(), id).unwrap_or_else(|| panic!("no trim {id}"))
    }

    /// Likewise of the catalogue with the tests' parts, for tests that fit some.
    #[cfg(test)]
    pub fn tunable(id: &str) -> Self {
        let catalogue = crate::catalogue::with_every_variant();
        Self::of_trim(&catalogue, id).unwrap_or_else(|| panic!("no trim {id}"))
    }

    /// `catalogue`'s `chassis` as it leaves the factory, with the factory's engine
    /// `option` for it. Bakes if its maps aren't shipped: not on the web (a car only to
    /// look at is `to_look_at`).
    #[cfg(any(test, server))]
    pub fn factory_in(catalogue: &Shared, chassis: usize, option: usize) -> Self {
        let (build, parts, car) = Self::stock(catalogue, chassis, option);
        let engine = EngineBuild::of_parts(&parts);
        Self::with_car(build, parts, engine, car)
    }

    /// `catalogue`'s trim `id` (a stock car) as it leaves the factory, if there's one.
    /// Bakes if its maps aren't shipped: not on the web (to look at: `looked_at`).
    #[cfg(any(test, server))]
    pub fn of_trim(catalogue: &Shared, id: &str) -> Option<Self> {
        let trim = catalogue.trims.iter().find(|trim| trim.id == id)?;
        let (build, parts) = trim.car.resolve(catalogue).ok()?;
        let engine = EngineBuild::of_parts(&parts);
        Some(Self::with_car(build, parts, engine, trim.car.clone()))
    }

    /// The car a player starts in (`Catalogue::start`), as it leaves the factory.
    #[cfg(any(test, server))]
    pub fn start_car(catalogue: &Shared) -> Self {
        let trim = &catalogue.trims[catalogue.start];
        Self::of_trim(catalogue, &trim.id).expect("a trim makes a car")
    }

    /// `catalogue`'s trim `id` as it leaves the factory, if there's one and its engine's
    /// maps come with the game (a factory engine's do, see `store`; none on the web):
    /// never baked, so the server's traffic is built without a bake on any target.
    pub fn shipped(catalogue: &Shared, id: &str) -> Option<Self> {
        let trim = catalogue.trims.iter().find(|trim| trim.id == id)?;
        let (build, parts) = trim.car.resolve(catalogue).ok()?;
        let maps = crate::physics::engine::maps::EngineMaps::stock(&parts.hardware())?;
        let engine = EngineBuild::on_maps(&parts, maps);
        Some(Self::with_car(build, parts, engine, trim.car.clone()))
    }

    /// What the stock car of `chassis` with its factory engine `option` is built of: its
    /// trim's (every factory engine of every chassis has one: a catalogue is checked so).
    fn stock(catalogue: &Shared, chassis: usize, option: usize) -> (CarBuild, Parts, Item) {
        let trim = crate::items::trim_of(catalogue, chassis, option).expect("a stock car's trim");
        let (build, parts) = trim.car.resolve(catalogue).expect("a trim makes a car");
        (build, parts, trim.car.clone())
    }

    /// `catalogue`'s `chassis` as it leaves the factory with its engine `option`, only to
    /// be looked at (in a showroom, in traffic): its engine's maps and tune are blank, so
    /// it must never be driven.
    pub fn to_look_at(catalogue: &Shared, chassis: usize, option: usize) -> Self {
        let (build, parts, car) = Self::stock(catalogue, chassis, option);
        let engine = EngineBuild::blank(&parts);
        Self::with_car(build, parts, engine, car)
    }

    /// The car `car` (a car's tree) makes, carrying `cargo`, only to be looked at (in a
    /// garage): blank engine maps and tune, never to be driven. None if it isn't a car.
    pub fn looked_at(catalogue: &Shared, car: &Item, cargo: &[Item]) -> Option<Self> {
        let (build, parts) = car.resolve(catalogue).ok()?;
        let engine = EngineBuild::blank(&parts);
        let mut setup = Self::with_car(build, parts, engine, car.clone());
        setup.set_cargo(cargo.to_vec());
        Some(setup)
    }

    pub fn axle(&self, front: bool) -> &AxleSetup {
        if front { &self.front } else { &self.rear }
    }

    /// Downforce area (m²) over the front and the rear axle with the body `lowered` this
    /// far below its design ride height at each (m): the ground effect grows as it comes
    /// nearer, and with the body pitched one end gains on the other.
    pub fn downforce(&self, lowered: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| {
            let ground = self.ground_area[i];
            let [least, most] = [GROUND_LEAST, GROUND_MOST].map(|share| (share - 1.0) * ground);
            // (A splitter alone ahead of the front axle lifts the rear: less than nothing there.)
            let change =
                (self.ground_effect[i] * lowered[i]).clamp(least.min(most), least.max(most));
            self.downforce_area[i] + change
        })
    }

    /// Sprung mass carried by the front or the rear axle (kg) with `litres` of fuel, and
    /// with the driver or without.
    fn axle_mass(&self, front: bool, litres: f32, driver: f32) -> f32 {
        let wheelbase = self.rear_z - self.front_z;
        let fuel = litres * fuel::DENSITY;
        // How far each mass is from the other axle.
        let lever = |z: f32| {
            if front {
                self.rear_z - z
            } else {
                z - self.front_z
            }
        };
        (self.sprung_mass * lever(0.0)
            + fuel * lever(self.tank_at.z)
            + driver * lever(self.driver_at.z))
            / wheelbase
    }

    /// Sprung mass carried by each wheel of the front or the rear axle (kg) with `litres`
    /// of fuel and the driver, on average (the driver's side carries more).
    fn corner_mass_with(&self, front: bool, litres: f32) -> f32 {
        self.axle_mass(front, litres, DRIVER_MASS) / 2.0
    }

    /// Sprung mass carried by each wheel of the front or the rear axle with half a tank
    /// and the driver, which the springs are matched to (kg).
    pub fn corner_mass(&self, front: bool) -> f32 {
        self.corner_mass_with(front, self.tank.litres / 2.0)
    }

    /// Mass of the whole car with `litres` of fuel and its driver (kg).
    pub fn mass_with(&self, litres: f32) -> f32 {
        self.kerb_mass_with(litres) + DRIVER_MASS
    }

    /// Share of the car's weight on the front axle with `litres` of fuel and its driver.
    pub fn front_weight_with(&self, litres: f32) -> f32 {
        let unsprung = self.front.unsprung_mass;
        (2.0 * self.corner_mass_with(true, litres) + 2.0 * unsprung) / self.mass_with(litres)
    }

    /// What each wheel (front left, front right, rear left, rear right) carries standing
    /// on level ground with `litres` of fuel and the driver (kg): each axle's share, the
    /// driver's side more. The body leans towards the driver, and each axle takes the
    /// driver's sideways moment by its share of the roll stiffness (springs and bar, each in
    /// series with the tire).
    pub fn corner_loads(&self, litres: f32) -> [f32; 4] {
        let track = self.track;
        let roll = [&self.front, &self.rear].map(|axle| {
            let rate = axle.wheel_rate() + 2.0 * axle.roll_bar;
            let tire = axle.tire.vertical_stiffness(axle.tire.inflation);
            rate * tire / (rate + tire)
        });
        let roll = [0, 1].map(|i| roll[i] * track[i] * track[i]);
        // The driver's moment about the centre line, positive to the left (kg·m).
        let lean = -DRIVER_MASS * self.driver_at.x;
        let mut loads = [0.0; 4];
        for (i, front) in [true, false].into_iter().enumerate() {
            let axle =
                self.axle_mass(front, litres, DRIVER_MASS) + 2.0 * self.axle(front).unsprung_mass;
            let across = lean * roll[i] / (roll[0] + roll[1]) / track[i];
            loads[2 * i] = axle / 2.0 + across;
            loads[2 * i + 1] = axle / 2.0 - across;
        }
        loads
    }

    /// Mass of the car with `litres` of fuel and nobody in it (kg): the kerb mass, as
    /// published figures go.
    pub fn kerb_mass_with(&self, litres: f32) -> f32 {
        let unsprung = 2.0 * (self.front.unsprung_mass + self.rear.unsprung_mass);
        self.sprung_mass + litres * fuel::DENSITY + unsprung
    }

    /// Share of the kerb mass with `litres` of fuel on the front axle.
    #[cfg(test)]
    pub fn kerb_front_weight_with(&self, litres: f32) -> f32 {
        let front = self.axle_mass(true, litres, 0.0) + 2.0 * self.front.unsprung_mass;
        front / self.kerb_mass_with(litres)
    }
}

/// Drag area per m² of a tire's front (width times diameter): about half of it stands in
/// the air, at a drag coefficient of about 0.6.
const TIRE_DRAG: f32 = 0.3;

/// Drag area (m²) `wheels` add over the factory's (less for smaller tires): the chassis'
/// own drag area is with those.
fn tire_drag(wheels: &[Wheel; 2], factory: &[Wheel; 2]) -> f32 {
    let front = |wheel: &Wheel| wheel.tire.width_m() * 2.0 * wheel.tire.radius();
    (0..2)
        .map(|i| 2.0 * TIRE_DRAG * (front(&wheels[i]) - front(&factory[i])))
        .sum()
}

/// The box around a chassis' body (and the `fitted` wheels on `track`, front and rear,
/// where they stand out), in the body's design frame: its origin on the ground midway
/// between the axles, forward -z.
pub fn body_box(chassis: &Chassis, track: [f32; 2], fitted: &[Wheel; 2]) -> Obb {
    let body = &chassis.body;
    let wheels = chassis.wheels();
    let top = (body.deck.iter().map(|p| p[1]))
        .chain(body.cabin.iter().map(|p| p[1]))
        .fold(0.0, f32::max);
    let ahead = body.hull_overhang.unwrap_or(body.front_overhang);
    let [nose, tail] = [0.0, body.length].map(|x| x - ahead - wheels.wheelbase / 2.0);
    let half_width = (0..2)
        .map(|i| (track[i] + fitted[i].tire.width_m()) / 2.0)
        .fold(body.width / 2.0, f32::max);
    Obb {
        center: Vec3::new(0.0, (body.floor + top) / 2.0, (nose + tail) / 2.0),
        axes: [Vec3::X, Vec3::Y, Vec3::Z],
        half: Vec3::new(half_width, (top - body.floor) / 2.0, (tail - nose) / 2.0),
    }
}

#[cfg(test)]
impl Default for CarSetup {
    /// The built-in catalogue's start car.
    fn default() -> Self {
        Self::start_car(&crate::catalogue::builtin())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    /// 0 to 1 (full throttle).
    pub throttle: f32,
    pub brake: f32,
    /// Clutch pedal travel (0 released, 1 pressed), if there's a pedal; without one the
    /// clutch works by itself.
    pub clutch: Option<f32>,
    /// -1 (right) to 1 (left), as a fraction of full lock.
    pub steer: f32,
    /// 0 to 1.
    pub handbrake: f32,
    /// The indicators and the hazard lights (worked by `Car::drive`).
    pub indicators: Indicators,
    /// The horn sounds: its button held and a horn fitted (`items::Horn::of`).
    pub horn: bool,
    /// The driver's press counters taken up, the farthest ahead each (see `Counters`). A
    /// new car counts from nought; none: the next input's are taken up as they are,
    /// pressing nothing (a player's car the server starts, or puts back afresh, whose
    /// player has pressed on for a while).
    pub counted: Option<Counters>,
}

/// The indicator stalk and the hazard switch: a side's press switches it on (the other
/// side off), another press switches it off; the hazard switch flashes both, over the
/// sides. A side cancels itself like a real stalk (`Indicators::step`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Indicators {
    /// The left and the right side switched on (at most one).
    pub sides: [bool; 2],
    pub hazards: bool,
    /// How far the car has turned towards the side on since it went on (rad).
    pub turned: f32,
    /// The most the steering wheel was turned towards it since (degrees).
    pub steered: f32,
}

/// A button the driver presses, rather than holds: its presses go to the car as a counter
/// (`Counters`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    IndicateLeft,
    IndicateRight,
    Hazards,
    ShiftUp,
    ShiftDown,
    /// The handbrake button: the parking brake on or off (`parking_brake_rule`).
    Handbrake,
    /// The ignition button: pressed with the engine running, it switches it off.
    Ignition,
    /// R: the rescue (the server's business, `net::shadow`).
    Reset,
    /// The game pulls the parking brake on (stopped at a shop's or an event's marker): on
    /// if the car is standing, whatever it was.
    Park,
}

/// How many `Button`s there are.
const BUTTONS: usize = 9;

/// The driver's presses of each `Button`, counted (`COUNTER_BITS` each, in the buttons'
/// order from the lowest bits), never cleared. A step's input carries them as they are
/// then, and the car counts only the presses ahead of those it took up
/// (`Controls::counted`, in its snapshot): a step the server drives again (its numbering
/// of the player's steps moved back, so that older inputs come again after newer ones),
/// an input guessed and then come late, or a step the game drives again after taking up
/// the server's state counts a press once, never twice and never none. Presses are never
/// plain flags in an input (see "Server authority").
///
/// A counter counts on from the one taken up by up to half its range; the rest is behind
/// it (an older input: nothing). Anything making inputs for a car of its own (AI
/// drivers, tests) starts from the car's (`DriverInput::for_car`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters(u64);

const COUNTER_BITS: u32 = 5;
const COUNTER: u64 = (1 << COUNTER_BITS) - 1;
/// The bits the counters take.
const COUNTERS: u64 = (1 << (COUNTER_BITS * BUTTONS as u32)) - 1;

impl Counters {
    fn shift(button: Button) -> u32 {
        COUNTER_BITS * button as u32
    }

    fn of(self, button: Button) -> u64 {
        self.0 >> Self::shift(button) & COUNTER
    }

    /// `button` pressed once more.
    pub fn press(&mut self, button: Button) {
        *self = self.pressed(button, 1);
    }

    /// The counters with `button` pressed `n` times more (wrapping).
    pub fn pressed(self, button: Button, n: u8) -> Self {
        let shift = Self::shift(button);
        let count = (self.of(button) + u64::from(n)) & COUNTER;
        Self(self.0 & !(COUNTER << shift) | count << shift)
    }

    /// How many presses of `button` these are ahead of `seen` (none if behind it).
    fn ahead(self, seen: Self, button: Button) -> Option<u8> {
        let ahead = self.of(button).wrapping_sub(seen.of(button)) & COUNTER;
        (ahead <= COUNTER / 2).then_some(ahead as u8)
    }

    /// The presses these are ahead of those taken up (`seen`), which take them up (none
    /// taken up yet: these are, pressing nothing). A counter behind counts nothing and
    /// isn't taken up.
    pub fn count(self, seen: &mut Option<Counters>) -> Pressed {
        let mut taken = seen.unwrap_or(self);
        let mut pressed = Pressed::default();
        for (i, presses) in pressed.0.iter_mut().enumerate() {
            let button = Button::ALL[i];
            if let Some(ahead) = self.ahead(taken, button) {
                *presses = ahead;
                taken = taken.pressed(button, ahead);
            }
        }
        *seen = Some(taken);
        pressed
    }
}

impl Button {
    pub const ALL: [Button; BUTTONS] = [
        Button::IndicateLeft,
        Button::IndicateRight,
        Button::Hazards,
        Button::ShiftUp,
        Button::ShiftDown,
        Button::Handbrake,
        Button::Ignition,
        Button::Reset,
        Button::Park,
    ];
}

/// The counters as they are (checked when loaded).
impl crate::snapshot::Snapshot for Counters {
    fn save(&self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn load(&mut self, r: &mut Reader) -> Option<()> {
        let bits: u64 = r.get()?;
        (bits & !COUNTERS == 0).then(|| *self = Self(bits))
    }
}

/// The presses of each `Button` in a step (`Counters::count`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pressed([u8; BUTTONS]);

impl Pressed {
    /// How many times `button` was pressed.
    pub fn of(self, button: Button) -> u8 {
        self.0[button as usize]
    }

    /// Whether it was.
    pub fn any(self, button: Button) -> bool {
        self.of(button) > 0
    }

    /// Shifts up less shifts down.
    pub fn shift(self) -> i8 {
        (i16::from(self.of(Button::ShiftUp)) - i16::from(self.of(Button::ShiftDown))) as i8
    }
}

/// A side cancels itself once the car has turned its way by this much (rad) since it
/// went on, or the steering wheel was turned its way by `CANCEL_WHEEL` (degrees), and the
/// wheel is back within `CANCEL_MIDDLE` (degrees) of the middle (or past it).
pub const CANCEL_TURN: f32 = 30.0 * std::f32::consts::PI / 180.0;
pub const CANCEL_WHEEL: f32 = 90.0;
pub const CANCEL_MIDDLE: f32 = 20.0;

impl Indicators {
    /// Which lamps flash: the left and the right.
    pub fn lamps(&self) -> [bool; 2] {
        if self.hazards { [true; 2] } else { self.sides }
    }

    /// A step: the presses (`sides`: left, right; `hazards`; how many each), how far the
    /// car turned left in it (rad) and where the steering wheel is (degrees, positive
    /// left).
    pub fn step(&mut self, sides: [u8; 2], hazards: u8, yaw: f32, wheel: f32) {
        self.hazards ^= hazards % 2 == 1;
        for (i, &presses) in sides.iter().enumerate() {
            for _ in 0..presses {
                let on = !self.sides[i];
                self.sides = [false; 2];
                self.sides[i] = on;
                self.turned = 0.0;
                self.steered = 0.0;
            }
        }
        let Some(i) = self.sides.iter().position(|&on| on) else {
            return;
        };
        let towards = if i == 0 { 1.0 } else { -1.0 };
        self.turned += yaw * towards;
        self.steered = self.steered.max(wheel * towards);
        let turned = self.turned > CANCEL_TURN || self.steered > CANCEL_WHEEL;
        if turned && wheel * towards < CANCEL_MIDDLE {
            *self = Self {
                hazards: self.hazards,
                ..default()
            };
        }
    }
}

crate::snapshot::snapshot!(Indicators {
    sides,
    hazards,
    turned,
    steered
});

/// Which way `Car::standing` faces (yaw, rad).
#[cfg(test)]
pub const STANDING_YAW: f32 = -0.75 * std::f32::consts::PI;

#[derive(Component, Clone)]
pub struct Car {
    pub setup: CarSetup,
    pub body: RigidBody,
    pub corners: [Corner; 4],
    pub drivetrain: Drivetrain,
    pub controls: Controls,
    /// What the front wheels do to the steering (positive turns them left), for force
    /// feedback.
    pub rack: crate::sim::steering::Rack,
    /// Traction control: whether it's on, and the share of the driver's throttle it
    /// lets through right now.
    pub traction_control: bool,
    pub traction: f32,
    /// The share of the brake pedal traction control puts on each wheel right now, to
    /// hold one spinning ahead of the other on its axle.
    pub traction_brake: [f32; 4],
    /// ABS: whether it's on, and the share of the brake pedal it lets through to each
    /// wheel right now.
    pub abs: bool,
    pub abs_pressure: [f32; 4],
    /// The fuel in the tank.
    pub fuel: Fuel,
    /// How hard the body (not the tires) has hit houses, trees, other cars and the ground
    /// since this was last taken (the crash sounds take it every frame): the speed the
    /// knocks changed (m/s), added up.
    pub knocks: f32,
    /// The parking brake (see `parking_brake_rule`): Space (or a handbrake button) pulls it
    /// on at a standstill or releases it, gas releases it. Cars start with it on.
    pub parking_brake: bool,
    /// The ignition button switched the engine off and is still held (it doesn't crank
    /// until let go).
    pub switching_off: bool,
    /// What its body's crashes did to it lately: a hard one switches the engine off.
    pub impact: crate::sim::impact::Impact,
    /// The driver was in a shop's scene last step (`in_scene`): coming out starts the
    /// engine.
    pub scene: bool,
    /// How long the car is held still yet (s): at an event's start, set where it's put
    /// (a hunter for the head start, racers for the countdown). The brakes are on whatever
    /// the driver does (the engine still revs).
    pub hold: f32,
    /// The weather it drives in (its world's, at the game time of its next step; see
    /// `crate::weather::Climate`), set by the server (`Shadow`); none: the reference
    /// conditions (`Ambient::REFERENCE`: tests, shops' and tools' cars).
    pub climate: Option<crate::weather::Climate>,
}

impl Car {
    /// A car at rest, slightly above the ground at (x, z), facing along `yaw`.
    pub fn spawn_at(setup: CarSetup, terrain: &Terrain, x: f32, z: f32, yaw: f32) -> Self {
        // A car with no wheel to stand on is put down on its body, just clear of the ground.
        let height = if setup.corners.iter().any(|corner| corner.contact) {
            setup.build.chassis().cg_height + 0.15
        } else {
            setup.hull.half.y - setup.hull.center.y + 0.01
        };
        // On top of whatever is there (a bridge's deck).
        let position = Vec3::new(x, terrain.ground(x, z, f32::INFINITY).height + height, z);
        Self::new(setup, position, Quat::from_rotation_y(yaw))
    }

    /// A car at rest at `position`, turned by `rotation`.
    pub fn new(setup: CarSetup, position: Vec3, rotation: Quat) -> Self {
        let body = RigidBody::new(position, rotation, setup.sprung_mass, setup.inertia);
        // Full of the grade its engine's factory fills it with.
        let fuel = Fuel::with(
            setup.tank.litres,
            Grade::petrol(setup.engine.parts.octane()),
        );
        let corners = std::array::from_fn(|n| {
            let (side, front) = ([-1.0, 1.0][n % 2], n < 2);
            let z = if front { setup.front_z } else { setup.rear_z };
            Corner::new(&setup.corners[n], side, z, front)
        });
        Self {
            drivetrain: Drivetrain::new(&setup.engine),
            setup,
            body,
            corners,
            // (Counting from nought: a player's car started for counters it never saw takes
            // them up afresh, `Controls::counted`.)
            controls: Controls {
                counted: Some(Counters::default()),
                ..default()
            },
            rack: Default::default(),
            traction_control: true,
            traction: 1.0,
            traction_brake: [0.0; 4],
            abs: true,
            abs_pressure: [1.0; 4],
            fuel,
            knocks: 0.0,
            parking_brake: true,
            switching_off: false,
            impact: default(),
            scene: false,
            hold: 0.0,
            climate: None,
        }
        .with_fuel_load()
    }

    /// The body's mass, balance and inertia with the fuel that's in the tank now.
    pub fn load_fuel(&mut self) {
        let body = &mut self.body;
        body.mass = self.setup.sprung_mass;
        body.inertia = self.setup.inertia;
        body.center = Vec3::ZERO;
        body.load(DRIVER_MASS, self.setup.driver_at);
        body.load(self.fuel.mass(), self.setup.tank_at);
        for &(mass, at) in &self.setup.cargo_load {
            body.load(mass, at);
        }
    }

    fn with_fuel_load(mut self) -> Self {
        self.load_fuel();
        self
    }

    /// Whether it can't drive on: its engine wrecked or unable to run, nothing driven (no
    /// gearbox, broken shafts…), a wheel missing, or its tank all but empty (what the
    /// special rescue is for).
    pub fn stranded(&self) -> bool {
        self.drivetrain.dead(&self.setup.engine)
            || self.fuel.litres() < STRANDED_LITRES
            || self.drivetrain.drive(&self.setup.engine).is_none()
            || self.setup.corners.iter().any(|corner| !corner.contact)
    }

    /// Fills (or drains) the tank to `fill` (a share of it).
    #[cfg(test)]
    pub fn refuel(&mut self, fill: f32) {
        let litres = fill.clamp(0.0, 1.0) * self.setup.tank.litres;
        self.fuel = Fuel::with(litres, Grade::petrol(self.setup.engine.parts.octane()));
        self.load_fuel();
    }

    /// Puts the car at rest at (x, z) in the xz plane, facing along `yaw`, as it was: its
    /// setup, fuel, all wear, the heat of its tires, brakes, coolant and oil, the engine
    /// running, stalled or switched off as it was, and the driver's settings. What heats up and cools
    /// quickly starts afresh, as in a new car: the exhaust and its gas, the engine bay, the
    /// clutch. In neutral with the parking brake on (in gear, a
    /// clutch pedal let up would stall it at once).
    pub fn place(&mut self, terrain: &Terrain, p: Vec2, yaw: f32) {
        let mut placed = Self::spawn_at(self.setup.clone(), terrain, p.x, p.y, yaw);
        placed.drivetrain.keep_engine_state(&self.drivetrain);
        placed.drivetrain.neutral();
        placed.parking_brake = true;
        placed.keep_settings(self);
        placed.fuel = self.fuel;
        placed.load_fuel();
        placed.drivetrain.engine.damage = self.drivetrain.engine.damage;
        placed.drivetrain.clutch_wear = self.drivetrain.clutch_wear;
        placed.drivetrain.gear_wear = self.drivetrain.gear_wear;
        // A broken shaft stays broken: only a workshop mends it.
        placed.drivetrain.shaft_wear = self.drivetrain.shaft_wear;
        placed.drivetrain.engine.thermal = self.drivetrain.engine.thermal;
        for (corner, old) in placed.corners.iter_mut().zip(&self.corners) {
            corner.tread = old.tread;
            corner.brake = old.brake;
            corner.brake.torque = 0.0;
        }
        // A hold goes on, and so does a shop's scene.
        placed.hold = self.hold;
        placed.scene = self.scene;
        placed.impact = self.impact.kept();
        *self = placed;
    }

    /// The car rebuilt as `setup` where it is and as it moves; its engine keeps its
    /// state (running or not) and wear if it's still the same engine, another engine is
    /// switched off (a shop's work: it starts coming out of the shop, `in_scene`).
    pub fn rebuilt(&self, setup: CarSetup) -> Self {
        let same_engine = setup.engine.parts == self.setup.engine.parts;
        let mut car = Self::new(setup, self.body.position, self.body.rotation);
        car.body.velocity = self.body.velocity;
        car.body.angular_velocity = self.body.angular_velocity;
        car.controls = self.controls;
        car.parking_brake = self.parking_brake;
        car.keep_settings(self);
        if same_engine {
            car.drivetrain.engine = self.drivetrain.engine;
            car.drivetrain.keep_engine_state(&self.drivetrain);
            car.impact = self.impact.kept();
        } else {
            car.drivetrain.stop();
        }
        let (new, old) = (&car.setup.build, &self.setup.build);
        // The same clutch and gearbox keep their wear.
        if new.clutch == old.clutch {
            car.drivetrain.clutch_wear = self.drivetrain.clutch_wear;
        }
        if new.gearbox == old.gearbox {
            car.drivetrain.gear_wear = self.drivetrain.gear_wear;
        }
        // Each shaft keeps its wear if it's the same shaft.
        let shafts = |setup: &CarSetup| {
            crate::items::shafts(&setup.build.catalogue, &setup.car).map(|s| s.map(|s| s.def))
        };
        for (i, (new, old)) in shafts(&car.setup)
            .iter()
            .zip(shafts(&self.setup))
            .enumerate()
        {
            if *new == old {
                car.drivetrain.shaft_wear[i] = self.drivetrain.shaft_wear[i];
            }
        }
        // Each axle keeps its tires' state if they're the same tires.
        let same_tires = |front: bool| {
            let axle = usize::from(!front);
            new.chassis == old.chassis && new.wheels[axle] == old.wheels[axle]
        };
        let same_tires = [true, false].map(same_tires);
        // Each corner keeps its brake's state if it's the same brake.
        let brakes = |setup: &CarSetup| {
            crate::items::corner_parts(&setup.build.catalogue, &setup.car).map(|corner| {
                [corner.caliper, corner.disc, corner.pads].map(|part| part.map(|part| part.def))
            })
        };
        let (new_brakes, old_brakes) = (brakes(&car.setup), brakes(&self.setup));
        for (n, (corner, old)) in car.corners.iter_mut().zip(&self.corners).enumerate() {
            corner.omega = old.omega;
            if same_tires[usize::from(!corner.front)] {
                corner.tread = old.tread;
            }
            if new_brakes[n] == old_brakes[n] {
                corner.brake = old.brake;
            }
        }
        car.fuel = self.fuel;
        // (Into a tank where there was none, the shop puts enough to drive to a gas station.)
        if self.setup.tank.litres <= 0.0 {
            car.fuel = Fuel::with(SHOP_FUEL, Grade::petrol(car.setup.engine.parts.octane()));
        }
        car.fuel.fit(&car.setup.tank);
        car.load_fuel();
        car.hold = self.hold;
        car.scene = self.scene;
        car
    }

    /// The step's input from the player's own game, whose `away` is the driver in a shop's
    /// scene: the engine is off there (switched off going in; the dyno starts it for a
    /// run), and coming out the car is in neutral with the parking brake on and its engine
    /// started (`start_engine`). Before `drive`, wherever the player's game or the server
    /// drives a player's car by such an input.
    pub fn in_scene(&mut self, away: bool) {
        if away {
            self.drivetrain.switch_off();
        } else if self.scene {
            self.drivetrain.neutral();
            self.parking_brake = true;
            self.start_engine();
        }
        self.scene = away;
    }

    /// Starts the engine at once (a car put into the world afresh, out of a shop, an
    /// event's round start), unless it can't run: dead (`Drivetrain::dead`) or its tank
    /// dry (`Fuel::dry`; it would die a moment later). Those stay as they were.
    pub fn start_engine(&mut self) {
        if !self.fuel.dry(&self.setup.tank) {
            self.drivetrain.start(&self.setup.engine);
        }
    }

    /// Takes the driver's settings (traction control, ABS) from the car this one replaces
    /// (the active car gets them from `DriverAids` anyway), and the presses it counted
    /// (`Controls::counted`: the driver's counters go on).
    pub fn keep_settings(&mut self, old: &Car) {
        self.traction_control = old.traction_control;
        self.abs = old.abs;
        self.controls.counted = old.controls.counted;
        self.climate = old.climate;
    }

    /// The weather its step of `dt` meets (`Ambient::REFERENCE` out of any climate), its
    /// climate's clock run on past the step.
    pub fn weather(&mut self, dt: f32) -> Ambient {
        let Some(climate) = &mut self.climate else {
            return Ambient::REFERENCE;
        };
        let (air, wet) = climate.now();
        climate.run(dt);
        Ambient::of(air, wet)
    }

    /// Puts it in `climate` (the server's word). A car new to the weather (`fresh`: put
    /// into the world afresh) has its tires and brakes at the air's temperature (a cold
    /// morning's tires colder); else only its clock is set.
    pub fn into_climate(&mut self, climate: crate::weather::Climate, fresh: bool) {
        self.climate = Some(climate);
        if fresh {
            let air = Ambient::of(climate.now().0, 0.0);
            for corner in &mut self.corners {
                corner.tread.cooled_to(air.tires);
                corner.brake.temperature = air.air;
            }
            self.drivetrain.engine.air = air.air;
        }
    }

    /// Brings every tread to its compound's best temperature, as after a few laps.
    #[cfg(test)]
    pub fn warm_tires(&mut self) {
        for (corner, axle) in self.corners.iter_mut().zip(&self.setup.corners) {
            corner.tread.warm(axle.tire.compound.best);
        }
    }

    /// A car built as `setup` standing on `terrain` (the tests' flat ground) at (-480,
    /// -480) facing `STANDING_YAW` (the longest run across it), warm tires, the parking
    /// brake off.
    #[cfg(test)]
    pub fn standing(setup: CarSetup, terrain: &Terrain) -> Self {
        let mut car = Self::spawn_at(setup, terrain, -480.0, -480.0, STANDING_YAW);
        car.warm_tires();
        car.parking_brake = false;
        car
    }

    /// Moving straight ahead at `speed` (m/s), the wheels rolling with it.
    #[cfg(test)]
    pub fn rolling(&mut self, speed: f32) {
        self.body.velocity = self.body.rotation * Vec3::NEG_Z * speed;
        for (corner, axle) in self.corners.iter_mut().zip(&self.setup.corners) {
            corner.omega = speed / axle.tire.radius;
        }
    }

    /// What the air does to the car now (N): the downforce over the front and the rear
    /// axle (the body as low as its wheels are up, as `sim` has it) and the drag.
    pub fn air(&self) -> ([f32; 2], f32) {
        let pressure = 0.5 * crate::sim::AIR_DENSITY * self.body.velocity.length_squared();
        let corners = &self.corners;
        let lowered = [0, 2].map(|i| (corners[i].travel + corners[i + 1].travel) / 2.0);
        let downforce = self.setup.downforce(lowered).map(|area| area * pressure);
        (downforce, self.setup.drag_area * pressure)
    }

    pub fn forward_speed(&self) -> f32 {
        self.body.velocity.dot(self.body.rotation * Vec3::NEG_Z)
    }

    /// What the speedometer reads: the gearbox output's speed (m/s), the driven wheels'
    /// rims averaged the way the differentials do. Reads high with wheelspin, zero with
    /// the wheels locked or the car carried.
    pub fn shaft_speed(&self) -> f32 {
        let shares = self.setup.engine.drive.shares();
        (self.corners.iter().zip(shares))
            .map(|(corner, share)| share * corner.omega * self.setup.axle(corner.front).tire.radius)
            .sum()
    }
}

crate::snapshot::snapshot!(Controls {
    throttle,
    brake,
    clutch,
    steer,
    handbrake,
    indicators,
    horn,
    counted
});

/// The car's state as it drives (see `snapshot`); its setup stays, and the body's mass
/// follows the fuel loaded.
impl crate::snapshot::Snapshot for Car {
    fn save(&self, out: &mut Vec<u8>) {
        self.body.save(out);
        self.corners.save(out);
        self.drivetrain.save(out);
        self.controls.save(out);
        self.rack.save(out);
        self.traction_control.save(out);
        self.traction.save(out);
        self.traction_brake.save(out);
        self.abs.save(out);
        self.abs_pressure.save(out);
        self.fuel.save(out);
        self.parking_brake.save(out);
        self.switching_off.save(out);
        self.impact.save(out);
        self.scene.save(out);
        self.hold.save(out);
        self.climate.save(out);
    }

    fn load(&mut self, r: &mut crate::net::wire::Reader) -> Option<()> {
        crate::snapshot::Snapshot::load(&mut self.body, r)?;
        self.corners.load(r)?;
        self.drivetrain.load(r)?;
        self.controls.load(r)?;
        self.rack.load(r)?;
        self.traction_control.load(r)?;
        self.traction.load(r)?;
        self.traction_brake.load(r)?;
        self.abs.load(r)?;
        self.abs_pressure.load(r)?;
        self.fuel.load(r)?;
        self.parking_brake.load(r)?;
        self.switching_off.load(r)?;
        self.impact.load(r)?;
        self.scene.load(r)?;
        self.hold.load(r)?;
        self.climate.load(r)?;
        // What another build's state could hold that this one hasn't got.
        if !self.drivetrain.fits(&self.setup.engine) {
            return None;
        }
        self.fuel.fit(&self.setup.tank);
        self.load_fuel();
        Some(())
    }
}

impl Car {
    /// Where a car's saved state (`snapshot`) has its body, without a car to load it into:
    /// the body comes first, its position first (checked as any load checks it).
    pub fn position_in(state: &[u8]) -> Option<Vec3> {
        let mut at = Vec3::ZERO;
        crate::snapshot::Snapshot::load(&mut at, &mut crate::net::wire::Reader::new(state))?;
        at.is_finite().then_some(at)
    }
}

impl Car {
    /// Takes up a saved state (`snapshot`) but for the body's place and motion: all its
    /// gauges show of the car while the server has it. Nothing if it isn't this car's.
    pub fn load_inside(&mut self, state: &[u8]) {
        let body = self.body.clone();
        if crate::snapshot::load(self, state) {
            self.body = body;
            // (The body weighs what's in the tank.)
            self.load_fuel();
        }
    }
}

/// Yaw angle of an orientation's forward (-z) direction.
pub fn heading(rotation: Quat) -> f32 {
    let forward = rotation * Vec3::NEG_Z;
    maths::atan2(-forward.x, -forward.z)
}

/// Settings kept between runs (`~/.config/car-sim/settings/*.cfg`).
pub(crate) const SETTINGS: Folder = Folder {
    cache: false,
    name: "settings",
    extension: "cfg",
    web_prefix: "car-sim-settings:",
};

/// The driver's choice of aids (traction control, ABS) with a steering wheel, the same for every car
/// and kept between runs (`~/.config/car-sim/settings/aids.cfg`): `take_input` puts them into each
/// step's input. On keys and a stick the driving mode has its own (`with`).
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct DriverAids {
    pub traction_control: bool,
    pub abs: bool,
}

impl Default for DriverAids {
    fn default() -> Self {
        Self {
            traction_control: true,
            abs: true,
        }
    }
}

impl DriverAids {
    /// Traction control and ABS as they count with `wheel`: the driver's choice where a steering
    /// wheel steers; else both on in the driving mode Safe, and in Drift traction control off, as
    /// it stops one, and ABS on.
    pub fn with(&self, wheel: &WheelInput) -> (bool, bool) {
        if wheel.wheel_steers() {
            (self.traction_control, self.abs)
        } else {
            (!wheel.drifts(), true)
        }
    }

    /// The saved choice, or the defaults.
    pub fn load() -> Self {
        SETTINGS
            .load("aids")
            .map_or_else(Self::default, |text| Self::from_text(&text))
    }

    pub fn save(&self) {
        if let Err(err) = SETTINGS.save("aids", &self.to_text()) {
            warn!("Couldn't save the driving aids: {err}");
        }
    }

    fn to_text(self) -> String {
        format!(
            "traction_control {}\nabs {}\n",
            self.traction_control, self.abs
        )
    }

    /// Reads what `to_text` wrote; unknown or broken lines are skipped.
    fn from_text(text: &str) -> Self {
        let mut aids = Self::default();
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let (Some(key), Some(Ok(on))) = (words.next(), words.next().map(str::parse)) else {
                continue;
            };
            match key {
                "traction_control" => aids.traction_control = on,
                "abs" => aids.abs = on,
                _ => {}
            }
        }
        aids
    }
}

/// Driving the car, and its entity following the simulation. Whether there is one is
/// up to the server.
pub struct CarPlugin;

impl Plugin for CarPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DriverAids::load())
            .add_message::<ReverseRefused>()
            .init_resource::<Away>()
            .init_resource::<Held>()
            .init_resource::<Spectating>()
            .init_resource::<Presses>()
            .init_resource::<StepInput>()
            .init_resource::<Correction>()
            .init_resource::<Ahead>()
            .add_systems(PreUpdate, gather_presses.after(crate::input::ReadWheel))
            .add_systems(
                FixedUpdate,
                (take_input, drive).chain().before(crate::sim::simulate),
            )
            .add_systems(
                RunFixedMainLoop,
                measure_ahead.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop),
            )
            .add_systems(Update, sync_transforms.in_set(Placed));
    }
}

/// The driver asked for reverse while the car was rolling (`drive` refused it).
#[derive(Message)]
pub struct ReverseRefused;
/// The driver is away from the wheel (in the dyno's room): the active car holds still,
/// as any other car does, and R does nothing.
#[derive(Resource, Default)]
pub struct Away(pub bool);

/// The active car is held at the start (a hunter during a car hunt's head start), as the
/// round's clock says (what holds it is `Car::hold`).
#[derive(Resource, Default)]
pub struct Held(pub bool);

/// The server has the active car, while it does, and why (`Taken`). Our game then
/// neither drives nor simulates the car (`ServerDriven`), it only shows it where the
/// server has it.
#[derive(Resource, Default)]
pub struct Spectating(pub Option<Taken>);

/// Why the server has a player's car.
#[derive(Clone, Debug, PartialEq)]
pub enum Taken {
    /// The rescue helicopter carries it: what it says about that
    /// (shown over the road).
    Rescued(String),
    /// Held while the player watches another (see `watching`): brakes on, parked.
    Held,
}

impl Spectating {
    /// What the server says about having the car, if anything (a rescue's notice).
    pub fn notice(&self) -> Option<&str> {
        match &self.0 {
            Some(Taken::Rescued(notice)) => Some(notice),
            _ => None,
        }
    }
}

/// On the active car while the server has it (see `Spectating`): not simulated or driven
/// here, it's shown where the server has it.
#[derive(Component)]
pub struct ServerDriven;

/// Where every car is drawn this frame is settled in this set (`Update`): each car's
/// `Transform` from its body (`sync_transforms`), the server's cars and, while the server
/// has ours, ours following its copy (`net::ClientPlugin`). What follows a car's
/// `Transform` goes after it: the camera run before some of it followed the car where it
/// was the frame before, on some frames and not others, as the executor had it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Placed;

/// What R does with a player's car (in an event's round, its rules): the server's
/// business (`net::shadow`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ResetRule {
    /// Has the rescue helicopter carry it to the nearest road.
    #[default]
    Road,
    /// Has the rescue helicopter carry it to this spot (map x, z), facing along this yaw
    /// (a race's last gate passed).
    Spot(Vec2, f32),
    /// Nothing.
    Never,
}

/// What the driver does in one simulation step: the wheel's and pedals' positions, the
/// buttons held, and the presses counted so far (see `DriverInput::take`, `Counters`). A car's own rules
/// turn it into controls (`Car::drive`), the same way wherever it's simulated, so a
/// step's input is all that has to go to the server for it to drive the car alike.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DriverInput {
    /// The front wheels' steering, -1 (right) to 1 (left) of full lock, and the pedals:
    /// as the game's filter made them from the driver's controls (`input::filter`), the
    /// car takes them as they are.
    pub steer: f32,
    pub throttle: f32,
    pub brake: f32,
    /// Clutch pedal travel, if there's a pedal.
    pub clutch: Option<f32>,
    /// A handbrake lever's travel, if it's a lever.
    pub handbrake: Option<f32>,
    /// A handbrake button held (its presses are `Button::Handbrake`'s).
    pub handbrake_held: bool,
    /// With an H-shifter: the gate the lever is in (0 between gates).
    pub shifter: Option<i8>,
    /// The ignition button held: the starter (its presses are `Button::Ignition`'s).
    pub ignition_held: bool,
    /// The horn's button held.
    pub horn: bool,
    /// Nobody's at the wheel (away in a shop's room): all brakes, nothing else.
    pub away: bool,
    /// The driver's aids (`DriverAids`).
    pub traction_control: bool,
    pub abs: bool,
    /// Every button's presses so far, counted (held on, never cleared).
    pub presses: Counters,
}

impl DriverInput {
    /// An input for `car` pressing nothing: its counters as the car took them up (for
    /// inputs made for a car of one's own, an AI driver's or a test's).
    pub fn for_car(car: &Car) -> Self {
        Self {
            presses: car.controls.counted.unwrap_or_default(),
            ..default()
        }
    }

    /// The same with `button` pressed `n` times more.
    pub fn pressing(self, button: Button, n: u8) -> Self {
        Self {
            presses: self.presses.pressed(button, n),
            ..self
        }
    }

    /// The same with `n` shifts up (down if negative) more.
    pub fn shifting(self, n: i8) -> Self {
        let button = if n < 0 {
            Button::ShiftDown
        } else {
            Button::ShiftUp
        };
        self.pressing(button, n.unsigned_abs())
    }

    /// Takes this step's input: the wheel as it is now, and the presses counted so far
    /// (`Counters`: each counts once however many steps a frame runs, none is lost when a
    /// frame runs none, and a step driven again counts none again). As precise as it
    /// goes over the network: the car is driven by exactly what the server is sent. A
    /// steering and pedals are filtered for `car`, the driven car before the step
    /// (`input::filter`): a throttle on keys limited by the profile's limit for the gear
    /// it's in (`input::throttle_limit`), keys and buttons ramped, so the server sees
    /// the same.
    pub fn take(wheel: &WheelInput, presses: &mut Presses, car: Option<&Car>) -> Self {
        let gear = car.map_or(0, |car| car.drivetrain.gear);
        let most = (wheel.throttle_limits.as_ref())
            .filter(|_| !wheel.safe() && !wheel.drifts())
            .map_or(1.0, |limits| crate::input::throttle_limit(limits, gear));
        let mut asked = crate::input::filter::Asked {
            steer: wheel.steer,
            stick: wheel.stick,
            steer_keys: wheel.steer_keys,
            countersteer_help: wheel.driving_mode.countersteer_help(),
            safe: wheel.safe(),
            throttle: wheel.throttle.unwrap_or(0.0) * most,
            brake: wheel.brake.unwrap_or(0.0),
            throttle_keys: wheel.throttle_keys,
            brake_keys: wheel.brake_keys,
            drift: None,
        };
        presses.drifting = match car {
            Some(car) if wheel.drifts() => presses.drifting.next(&asked, car, crate::sim::STEP),
            _ => default(),
        };
        asked.drift = wheel.drifts().then_some(presses.drifting);
        let input = Self {
            clutch: wheel.clutch,
            handbrake: wheel.handbrake,
            handbrake_held: wheel.handbrake_held,
            shifter: wheel.shifter,
            ignition_held: wheel.ignition_held,
            horn: wheel.horn,
            away: false,
            traction_control: true,
            abs: true,
            presses: presses.counters,
            ..default()
        };
        crate::input::filter::filtered(input, &asked, car, crate::sim::STEP).sent()
    }

    /// The input as the other end reads it.
    pub fn sent(&self) -> Self {
        decode(&encode(self)).expect("an input reads back")
    }
}

/// A share of the way (0 to 1) in 16 bits.
fn put_share(x: f32, out: &mut Vec<u8>) {
    ((x.clamp(0.0, 1.0) * 65535.0).round() as u16).put(out);
}

fn get_share(r: &mut Reader) -> Option<f32> {
    Some(f32::from(r.get::<u16>()?) / 65535.0)
}

/// About ten bytes: which of the optional ones there are and the buttons held as bits (16),
/// the axes in 16 bits (steering signed), the shifter's gate, and the press counters in
/// six bytes when not all nought (the last flag says so).
impl Wire for DriverInput {
    fn put(&self, out: &mut Vec<u8>) {
        let bits = [
            false,
            self.clutch.is_some(),
            self.handbrake.is_some(),
            self.shifter.is_some(),
            self.horn,
            self.handbrake_held,
            false,
            self.ignition_held,
            self.away,
            false,
            false,
            false,
            self.traction_control,
            self.abs,
            false,
            self.presses != Counters::default(),
        ];
        let flags = (bits.iter().enumerate()).fold(0u16, |f, (i, &b)| f | (u16::from(b) << i));
        flags.put(out);
        ((self.steer.clamp(-1.0, 1.0) * 32767.0).round() as i16).put(out);
        put_share(self.throttle, out);
        put_share(self.brake, out);
        if let Some(clutch) = self.clutch {
            put_share(clutch, out);
        }
        if let Some(handbrake) = self.handbrake {
            put_share(handbrake, out);
        }
        if let Some(gate) = self.shifter {
            gate.put(out);
        }
        if self.presses != Counters::default() {
            let bits = self.presses.0;
            (bits as u32).put(out);
            ((bits >> 32) as u16).put(out);
        }
    }

    fn get(r: &mut Reader) -> Option<Self> {
        let flags: u16 = r.get()?;
        let bit = |i: u32| flags & (1 << i) != 0;
        // (Bits 0, 6, 9, 10, 11 and 14 are unused.)
        if [0, 6, 9, 10, 11, 14].into_iter().any(bit) {
            return None;
        }
        let steer = f32::from(r.get::<i16>()?) / 32767.0;
        let throttle = get_share(r)?;
        let brake = get_share(r)?;
        let mut optional = |on: bool| -> Option<Option<f32>> {
            if on {
                get_share(r).map(Some)
            } else {
                Some(None)
            }
        };
        let clutch = optional(bit(1))?;
        let handbrake = optional(bit(2))?;
        let shifter = if bit(3) {
            let gate: i8 = r.get()?;
            (-1..=8).contains(&gate).then_some(gate)?;
            Some(gate)
        } else {
            None
        };
        let presses = if bit(15) {
            let low: u32 = r.get()?;
            let high: u16 = r.get()?;
            u64::from(low) | u64::from(high) << 32
        } else {
            0
        };
        if bit(15) && !(1..=COUNTERS).contains(&presses) {
            return None;
        }
        Some(Self {
            steer: steer.clamp(-1.0, 1.0),
            throttle,
            brake,
            horn: bit(4),
            clutch,
            handbrake,
            handbrake_held: bit(5),
            shifter,
            ignition_held: bit(7),
            away: bit(8),
            traction_control: bit(12),
            abs: bit(13),
            presses: Counters(presses),
        })
    }
}

/// The buttons pressed, counted for the next simulation step's input (frames and steps
/// don't line up; never cleared, see `Counters`). The game presses `Button::Park` itself.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Presses {
    pub counters: Counters,
    /// How far the driving mode Drift's drift has come (`input::filter::Drifting`).
    pub drifting: crate::input::filter::Drifting,
}

/// The simulation step under way (or the last), numbered from the start, and the driver's
/// input to the active car in it.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct StepInput {
    pub step: u32,
    pub input: DriverInput,
}

/// Gathers the presses of this frame for the next simulation step.
fn gather_presses(wheel: Res<WheelInput>, mut presses: ResMut<Presses>) {
    let pressed = [
        (wheel.indicate_left, Button::IndicateLeft),
        (wheel.indicate_right, Button::IndicateRight),
        (wheel.hazards, Button::Hazards),
        (wheel.shift_up, Button::ShiftUp),
        (wheel.shift_down, Button::ShiftDown),
        (wheel.handbrake_toggle, Button::Handbrake),
        (wheel.ignition, Button::Ignition),
        (wheel.reset, Button::Reset),
    ];
    for (_, button) in pressed.into_iter().filter(|(on, _)| *on) {
        presses.counters.press(button);
    }
}

/// This step's input from the wheel, and whether the driver is at it, filtered for the
/// driven car as it is now (the throttle's limit on keys the gear's it's in: an
/// automatic's, not its lever's).
pub fn take_input(
    wheel: Res<WheelInput>,
    mut presses: ResMut<Presses>,
    away: Res<Away>,
    aids: Res<DriverAids>,
    cars: Query<&Car, Without<ServerDriven>>,
    mut input: ResMut<StepInput>,
) {
    let mut taken = DriverInput::take(&wheel, &mut presses, cars.single().ok());
    taken.away = away.0;
    (taken.traction_control, taken.abs) = aids.with(&wheel);
    input.step = input.step.wrapping_add(1);
    input.input = taken;
}

/// The step's input drives the car. (R is for the server: it does nothing here.)
pub fn drive(
    input: Res<StepInput>,
    mut cars: Query<&mut Car, Without<ServerDriven>>,
    mut refused: MessageWriter<ReverseRefused>,
) {
    let Ok(mut car) = cars.single_mut() else {
        return;
    };
    car.in_scene(input.input.away);
    if car.drive(&input.input, crate::sim::STEP) {
        refused.write(ReverseRefused);
    }
}

impl Car {
    /// The presses `input` would count, without taking them up (R, which the server
    /// acts on before the car is driven).
    pub fn pressed(&self, input: &DriverInput) -> Pressed {
        input.presses.count(&mut self.controls.counted.clone())
    }

    /// The parking brake on, if the car is standing (`Button::Park`; the server's own
    /// while it holds the car).
    pub fn park(&mut self) {
        if self.forward_speed().abs() < PARKING_SPEED {
            self.parking_brake = true;
        }
    }

    /// The driver's `input` for a step of `dt` to the car's controls, by the car's rules:
    /// Q/E (or the paddles, or an H-shifter) change gear, the ignition button held runs
    /// the starter and pressed while running switches the engine off, keys steer
    /// rate-limited, the handbrake button works the parking brake (`parking_brake_rule`),
    /// the indicators cancel themselves (`Indicators::step`). Says whether reverse was asked for while rolling (and refused).
    pub fn drive(&mut self, input: &DriverInput, dt: f32) -> bool {
        self.traction_control = input.traction_control;
        self.abs = input.abs;
        let held = self.hold > 0.0;
        self.hold = (self.hold - dt).max(0.0);
        // (Taken up whatever: presses while nobody's at the wheel count for nothing.)
        let pressed = input.presses.count(&mut self.controls.counted);
        self.impact.away = input.away;
        if pressed.any(Button::Park) {
            self.park();
        }
        if input.away {
            self.controls = Controls {
                brake: 1.0,
                handbrake: 1.0,
                indicators: self.controls.indicators,
                counted: self.controls.counted,
                ..default()
            };
            self.drivetrain.grinding = None;
            self.drivetrain.starter = false;
            return false;
        }
        let speed = self.forward_speed();
        let Car {
            setup,
            body,
            corners,
            drivetrain,
            controls: c,
            parking_brake,
            switching_off,
            ..
        } = self;
        // The ignition button: held, it runs the starter; pressed with the engine running,
        // it switches it off (and holding on after that doesn't crank).
        if !input.ignition_held {
            *switching_off = false;
        }
        c.clutch = input.clutch;
        if pressed.any(Button::Ignition) && drivetrain.running {
            drivetrain.switch_off();
            *switching_off = true;
        }
        drivetrain.starter = input.ignition_held && !*switching_off;
        c.horn = input.horn && crate::items::Horn::of(&setup.build.catalogue, &setup.car).is_some();
        let gear = drivetrain.selected_gear();
        let shift = pressed.shift();
        let shares = setup.engine.drive.shares();
        let wheel_omega = (0..4).map(|i| shares[i] * corners[i].omega).sum();
        let refused = if setup.engine.automatic.is_some() {
            // An automatic's lever: shift up and down move it, in M they shift gears (an
            // H-shifter's gates do nothing; its sequential buttons and the paddles are
            // shift up and down).
            drivetrain.grinding = None;
            shift != 0 && drivetrain.shift_by(&setup.engine, shift, wheel_omega, speed)
        } else {
            if let Some(gate) = input.shifter {
                drivetrain.select_gate(&setup.engine, gate, speed, wheel_omega);
            } else {
                drivetrain.grinding = None;
            }
            if input.shifter.is_none() && shift != 0 {
                // Q/E or the paddles shift down/up.
                drivetrain.shift_by(&setup.engine, shift, wheel_omega, speed);
            }
            let wants_reverse = match input.shifter {
                Some(gate) => gate < 0,
                None => shift < 0 && gear == 0,
            };
            wants_reverse && drivetrain.selected_gear() >= 0 && speed.abs() >= REVERSE_SPEED
        };
        // The pedals and the steering as sent: the game filtered them (`input::filter`).
        let (go, stop) = (input.throttle, input.brake);
        c.throttle = go;
        c.brake = stop;
        let pull;
        (*parking_brake, pull) = parking_brake_rule(
            *parking_brake,
            pressed.of(Button::Handbrake) % 2 == 1,
            input.handbrake_held,
            go,
            speed,
        );
        // A lever works directly, on top of it.
        c.handbrake = pull.max(input.handbrake.unwrap_or(0.0));
        if held {
            c.brake = 1.0;
            c.handbrake = 1.0;
        }
        c.steer = input.steer;
        let yaw = body.angular_velocity.dot(body.rotation * Vec3::Y) * dt;
        let wheel = c.steer * setup.build.chassis().wheel_range / 2.0;
        let sides = [Button::IndicateLeft, Button::IndicateRight].map(|b| pressed.of(b));
        c.indicators
            .step(sides, pressed.of(Button::Hazards), yaw, wheel);
        refused
    }
}

/// Below this speed (m/s) a handbrake press pulls the parking brake on.
pub const PARKING_SPEED: f32 = 0.5;

/// The handbrake button (Space) and the gas on the parking brake: pressed while it's on,
/// it comes off; pressed standing, it goes on; pressed while driving, it only brakes while
/// held (user's decision). Any gas releases it, whatever the gear or
/// clutch. Gives the parking brake and how hard the handbrake pulls.
pub fn parking_brake_rule(
    on: bool,
    pressed: bool,
    held: bool,
    throttle: f32,
    speed: f32,
) -> (bool, f32) {
    let mut on = on;
    if pressed {
        on = !on && speed.abs() < PARKING_SPEED;
    }
    if throttle > 0.0 {
        on = false;
    }
    (on, if on || held { 1.0 } else { 0.0 })
}

/// How quickly what's drawn of the active car closes on where it is after a correction
/// (s, the time constant), and the correction past which it's drawn there at once (m).
const CORRECTION_TIME: f32 = 0.1;
const CORRECTION_SNAP: f32 = 4.0;

/// How far what's drawn of the active car is from the car: after the server corrected it
/// (see `net::predict`), it's drawn where it was and glides to where it is, the view with
/// it, rather than jumping.
#[derive(Resource, Default)]
pub struct Correction {
    pub offset: Vec3,
    /// Turns the car's rotation to the drawn one.
    pub turn: Quat,
}

impl Correction {
    /// The active car was moved from (`position`, `rotation`) to where it is now by a
    /// correction: what's drawn stays put.
    pub fn moved(&mut self, car: &Car, position: Vec3, rotation: Quat) {
        self.offset += position - car.body.position;
        self.turn = (self.turn * rotation * car.body.rotation.inverse()).normalize();
        if self.offset.length() > CORRECTION_SNAP {
            *self = Self::default();
        }
    }
}

/// How far past the last simulation step's end each frame is drawn (s of simulated time:
/// the fixed step's overstep as a share of the step, times `sim::STEP`, so the server's
/// clock and ours agree on it). Everything moving by the steps is drawn carried on by it
/// from where the step left it, so it moves with the frame's own time, not in the steps'
/// (on a 144 Hz screen a step shows one frame or two, unevenly): our car
/// (`sync_transforms`), its wheels' spin (`looks::show_cars`), the remote cars and their
/// helicopters and rockets (`net::client`'s `move_cars`, `RemoteCar::shown_at`) and the
/// trains (`rail::show`). Carried on from the step's own velocities only, so nothing is
/// carried across a jump (a move, a rescue, a rebuild). Drawing only: the physics, sound
/// and force feedback stay on the steps. `off` (the screenshots, unless `AHEAD=1`) draws
/// everything as of the step.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Ahead {
    time: f32,
    pub off: bool,
}

impl Ahead {
    /// How far past the last step this frame is drawn (s; 0 while `off`).
    pub fn time(&self) -> f32 {
        if self.off { 0.0 } else { self.time }
    }

    /// Nothing carried on while `off`.
    pub fn switched(off: bool) -> Self {
        Self { time: 0.0, off }
    }

    /// Drawn `time` past the step (a test's).
    #[cfg(test)]
    pub fn at(time: f32) -> Self {
        Self { time, off: false }
    }
}

/// After the frame's steps: how far past the last one the frame is (`Ahead`).
fn measure_ahead(fixed: Res<Time<Fixed>>, mut ahead: ResMut<Ahead>) {
    let time = fixed.overstep_fraction() * crate::sim::STEP;
    if ahead.time != time {
        ahead.time = time;
    }
}

/// A pose as of a step (`position`, `rotation`) carried on `ahead` s at its own
/// `velocity` and `turning` (rad/s, world): where it's drawn (see `Ahead`).
pub fn carried_on(
    (position, rotation): (Vec3, Quat),
    velocity: Vec3,
    turning: Vec3,
    ahead: f32,
) -> (Vec3, Quat) {
    if ahead == 0.0 {
        return (position, rotation);
    }
    (
        position + velocity * ahead,
        (Quat::from_scaled_axis(turning * ahead) * rotation).normalize(),
    )
}

/// The car's entity where the car is drawn: carried on from its last step to the frame's
/// time (`Ahead`), and off it by the `Correction` gliding away.
pub fn sync_transforms(
    (time, ahead): (Res<Time>, Res<Ahead>),
    mut correction: ResMut<Correction>,
    mut cars: Query<(&Car, &mut Transform)>,
) {
    let fade = maths::exp(-time.delta_secs() / CORRECTION_TIME);
    correction.offset *= fade;
    correction.turn = Quat::IDENTITY.slerp(correction.turn, fade);
    if let Ok((car, mut transform)) = cars.single_mut() {
        let body = &car.body;
        let (position, rotation) = carried_on(
            (body.position, body.rotation),
            body.velocity,
            body.angular_velocity,
            ahead.time(),
        );
        transform.translation = position + correction.offset;
        transform.rotation = correction.turn * rotation;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pose carried on is moved at its velocity and turned at its turn for the time
    /// past the step, and not at all at none.
    #[test]
    fn a_pose_is_carried_on_at_its_own_velocity_and_turn() {
        let pose = (Vec3::new(10.0, 1.0, -5.0), Quat::from_rotation_y(0.3));
        let (velocity, turning) = (Vec3::new(0.0, 0.5, -30.0), Vec3::new(0.0, 0.8, 0.0));
        let ahead = 0.25 * crate::sim::STEP;
        let (position, rotation) = carried_on(pose, velocity, turning, ahead);
        assert!(position.distance(pose.0 + velocity * ahead) < 1e-6);
        let turned = Quat::from_rotation_y(0.3 + 0.8 * ahead);
        assert!(same_turn(rotation, turned), "{rotation} for {turned}");
        assert_eq!(carried_on(pose, velocity, turning, 0.0), pose);
    }

    /// Whether two rotations are the same (either sign).
    fn same_turn(a: Quat, b: Quat) -> bool {
        a.abs_diff_eq(b, 1e-6) || a.abs_diff_eq(-b, 1e-6)
    }

    /// Our car's entity, drawn `ahead` past its step (`sync_transforms`).
    fn drawn(world: &mut World, ahead: f32) -> Transform {
        use bevy::ecs::system::RunSystemOnce;
        world.insert_resource(Ahead::at(ahead));
        world.run_system_once(sync_transforms).unwrap();
        *world.query::<&Transform>().single(world).unwrap()
    }

    /// Our car is drawn where its step left it carried on to the frame's time, so it
    /// moves with each frame however far past a step it is; put somewhere else (a move, a
    /// rescue set down, a rebuild), it's drawn carried on at the velocity it has there,
    /// never at the one it had before the jump.
    #[test]
    fn our_car_is_drawn_at_the_frames_time_and_never_carried_across_a_jump() {
        let terrain = Terrain::flat();
        let mut car = Car::standing(CarSetup::default(), &terrain);
        car.rolling(30.0);
        car.body.angular_velocity = Vec3::new(0.0, 0.6, 0.0);
        let body = car.body.clone();
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<Correction>();
        let entity = world.spawn((car, Transform::default())).id();
        let mut last = None;
        for share in [0.0, 0.3, 0.7, 0.95] {
            let ahead = share * crate::sim::STEP;
            let at = drawn(&mut world, ahead);
            assert!(
                at.translation
                    .distance(body.position + body.velocity * ahead)
                    < 1e-5
            );
            let turned = Quat::from_rotation_y(0.6 * ahead) * body.rotation;
            assert!(
                same_turn(at.rotation, turned),
                "{} for {turned}",
                at.rotation
            );
            if let Some(last) = last {
                assert!(at.translation.distance(last) > 0.05, "moved on");
            }
            last = Some(at.translation);
        }
        // Moved by the server, standing.
        let mut car = world.get_mut::<Car>(entity).unwrap();
        car.place(&terrain, Vec2::new(200.0, 40.0), 1.0);
        let placed = car.body.clone();
        assert_eq!(placed.velocity, Vec3::ZERO);
        for share in [0.0, 0.5, 0.9] {
            let at = drawn(&mut world, share * crate::sim::STEP);
            assert_eq!(at.translation, placed.position);
            assert!(same_turn(at.rotation, placed.rotation));
        }
    }

    /// A subframe with wider pickup points moves its axle's wheels out by half of what it
    /// adds, each side: the linkage, the bar's leverage, the hull and the room left in the
    /// arches follow, and nothing else of the car changes. Every subframe made so far adds
    /// nothing.
    #[test]
    fn a_wider_subframe_widens_the_track() {
        let builtin = crate::catalogue::builtin();
        for def in &builtin.defs {
            if let Does::FrontSubframe { wider, .. } | Does::RearSubframe { wider, .. } = def.does {
                // Only the wide-track subframes made for a car (`Wide`).
                assert!(wider == 0.0 || def.id.ends_with(".wide"), "{}", def.id);
            }
        }
        let stock = CarSetup::of_trim(&builtin, "vireo.1-6").unwrap();
        let catalogue = crate::catalogue::builtin_changed(|c| {
            for def in &mut c.defs {
                match (def.id.as_str(), &mut def.does) {
                    ("vireo.front-subframe", Does::FrontSubframe { wider, .. }) => *wider = 0.05,
                    ("vireo.rear-subframe", Does::RearSubframe { wider, .. }) => *wider = 0.08,
                    _ => {}
                }
            }
        });
        let wide = CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let chassis = stock.build.chassis();
        assert_eq!(stock.track, chassis.track);
        assert_eq!(
            wide.track,
            [chassis.track[0] + 0.05, chassis.track[1] + 0.08]
        );
        for (axle, out) in [(true, 0.025), (false, 0.04)] {
            let (was, now) = (stock.axle(axle).geometry, wide.axle(axle).geometry);
            for (was, now) in [
                (was.wheel_center, now.wheel_center),
                (was.lower_ball, now.lower_ball),
                (was.lower_pivot, now.lower_pivot),
            ] {
                assert!((now.x - was.x - out).abs() < 1e-6 && now.y == was.y);
            }
            // The same bar twists less for the same roll on a wider track.
            let i = usize::from(!axle);
            let leverage = maths::powi(stock.track[i] / wide.track[i], 2);
            let bar = wide.axle(axle).roll_bar / stock.axle(axle).roll_bar;
            assert!((bar - leverage).abs() < 1e-5, "{bar} for {leverage}");
            assert_eq!(wide.axle(axle).spring_rate, stock.axle(axle).spring_rate);
        }
        assert_eq!(wide.sprung_mass, stock.sprung_mass);
        assert_eq!(wide.inertia, stock.inertia);
        // The wheels stand out past the body's sides now, and the hull with them.
        let outside = (wide.track[1] + wide.build.wheels[1].tire.width_m()) / 2.0;
        assert!(outside > chassis.body.width / 2.0);
        assert_eq!(wide.hull.half.x, outside);
        assert_eq!(stock.hull.half.x, chassis.body.width / 2.0);
        // As much less tire fits the arches as the wheel moved out.
        let room = |setup: &CarSetup, axle| {
            crate::items::wheel_room(&setup.build.catalogue, &setup.car, axle).width
        };
        assert_eq!(room(&wide, 0), room(&stock, 0) - 50);
        assert_eq!(room(&wide, 1), room(&stock, 1) - 80);
    }

    /// A wheel with less offset stands further out of the same arms: the track and its
    /// leverage, the hull and the room in the arches follow, and the steering axis stays where
    /// it was, so the patch moves out from it (the scrub radius). As much more face on the hub
    /// does the same. On its factory's hubs and wheels every car has its chassis' track.
    #[test]
    fn offset_moves_the_wheel_out_of_the_same_arms() {
        use crate::wheels::{Rim, TireSize, Wheel};
        let builtin = crate::catalogue::builtin();
        for trim in &builtin.trims {
            assert_eq!(crate::items::wheels_out(&builtin, &trim.car), [0.0; 2]);
        }
        let every = crate::catalogue::with_every_variant();
        let own = Rim::plain(14, 55);
        let out = Rim { et: 25, ..own };
        let catalogue = crate::catalogue::changed(&every, |catalogue| {
            let made = (catalogue.defs.iter_mut()).find(|def| def.id == "rim.alloy");
            let variant = &mut made.unwrap().variants[0];
            (variant.size, variant.name) = (crate::items::Size::Rim(out), out.fitment());
        });
        let tire = TireSize {
            width: 185,
            aspect: 60,
            rim: 14,
        };
        let on = |catalogue: &crate::catalogue::Shared, rim: Rim| {
            let stock = CarSetup::of_trim(catalogue, "vireo.1-6").unwrap();
            let mut build = stock.build.clone();
            let compound = build.wheels[0].compound;
            build.wheels = [Wheel {
                rim,
                ..Wheel::plain(14, 55, tire, compound)
            }; 2];
            CarSetup::new(build, stock.engine.parts, stock.engine.build)
        };
        let (was, now) = (on(&every, own), on(&catalogue, out));
        assert_eq!(was.track, was.build.chassis().track);
        for (i, front) in [(0, true), (1, false)] {
            assert!((now.track[i] - was.track[i] - 0.04).abs() < 1e-6);
            let (a, b) = (was.axle(front), now.axle(front));
            assert_eq!(a.geometry.lower_ball, b.geometry.lower_ball);
            assert_eq!(a.geometry.upper_ball, b.geometry.upper_ball);
            let moved = b.geometry.wheel_center - a.geometry.wheel_center;
            assert!((moved.x - 0.02).abs() < 1e-6 && moved.y == 0.0);
            assert!(b.roll_bar < a.roll_bar);
            assert_eq!(a.unsprung_mass, b.unsprung_mass);
            let room = |setup: &CarSetup| {
                crate::items::wheel_room(&setup.build.catalogue, &setup.car, i).width
            };
            assert_eq!(room(&now), room(&was) - 40);
        }
        // The same from the hubs.
        let hubs = crate::catalogue::changed(&every, |catalogue| {
            for def in &mut catalogue.defs {
                if let (true, Does::Hub(hub)) = (def.id.starts_with("vireo."), &mut def.does) {
                    hub.face += 0.02;
                }
            }
        });
        let faced = on(&hubs, own);
        assert!((faced.track[0] - now.track[0]).abs() < 1e-6);
    }

    /// The parts hung on the shell carry their own masses, and a car as it leaves the
    /// factory carries them in its body as the chassis' mass did before: to the bit, so
    /// stock cars drive as they did.
    #[test]
    fn factory_bodies_weigh_what_the_shells_did() {
        let catalogue = crate::catalogue::builtin();
        for (chassis, made) in catalogue.chassis.iter().enumerate() {
            let before = match made.name.as_str() {
                "Vireo" => 770.0,
                "Merrow" => 780.0,
                "Tessel" => 820.0,
                "Aldine" => 960.0,
                "Bothy" => 1150.0,
                "Harlow" => 1055.0,
                "Corwin" => 785.0,
                "Skerry" => 250.0,
                "Linnet" => 615.0,
                "Pipit" => 700.0,
                "Shrike" => 969.6,
                name => panic!("{name}: no mass to hold it to"),
            };
            assert_eq!(factory_body(&catalogue, chassis), before, "{}", made.name);
        }
    }

    /// A traffic car weighs what the factory car of its chassis does, all its parts counted.
    #[test]
    fn traffic_weighs_the_factory_cars() {
        let catalogue = crate::catalogue::builtin();
        for (chassis, made) in catalogue.chassis.iter().enumerate() {
            let trim = crate::items::base_trim(&catalogue, chassis).unwrap();
            let kerb = CarSetup::looked_at(&catalogue, &trim.car, &[])
                .unwrap()
                .kerb_mass_with(0.0);
            let traffic = factory_mass(&catalogue, chassis);
            println!("{}: {traffic:.0} kg", made.name);
            assert!(
                (traffic - kerb).abs() < 0.01,
                "{}: {traffic} {kerb}",
                made.name
            );
        }
    }

    /// The game never bakes: the showroom's, the garage's and the gift scene's cars of a
    /// build whose maps aren't shipped (`looked_at`, `to_look_at`) are built without a
    /// bake on the game's thread (the dyno's trial: see
    /// `the_dyno_fits_a_cam_change_with_the_servers_maps`). A bake there would count.
    #[test]
    fn cars_only_looked_at_bake_nothing() {
        use crate::physics::engine::maps::{Bake, EngineMaps, game_side_here, stray_bakes};
        game_side_here();
        let catalogue = crate::catalogue::builtin();
        let trim = crate::catalogue::trim(&catalogue, "vireo.1-6");
        let (build, mut parts) = trim.car.resolve(&catalogue).unwrap();
        parts.intake_timing = 6.0;
        let hardware = parts.hardware();
        assert!(
            EngineMaps::stock(&hardware).is_none(),
            "maps shipped for it"
        );
        let car = crate::items::assemble(&catalogue, Some(&trim.car), &build, &parts).unwrap();
        let looked = CarSetup::looked_at(&catalogue, &car, &[]).expect("a car");
        assert_eq!(looked.engine.build.hardware, hardware);
        let shown = CarSetup::to_look_at(&catalogue, 0, 0);
        assert!(shown.hull.half.x > 0.0);
        assert_eq!(stray_bakes(), 0);
        // A bake started here is counted (and an error; a panic in debug builds).
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Bake::new(&hardware)));
        assert_eq!(stray_bakes(), 1);
    }

    /// Drives `car` for `seconds` (from `from`) on `terrain` with the controls changing all
    /// the time: gas, brakes (ABS), steering, shifts up and down, the handbrake.
    fn drive_about(car: &mut Car, terrain: &Terrain, from: f32, seconds: f32) {
        let dt = crate::sim::STEP;
        let steps = (seconds / dt) as usize;
        for i in 0..steps {
            let t = from + i as f32 * dt;
            let input = DriverInput {
                steer: 0.4 * maths::sin(t * 0.7),
                throttle: (0.5 + 0.5 * maths::sin(t * 0.5)).clamp(0.0, 1.0),
                brake: (2.0 * (maths::sin(t * 0.9 + 3.0) - 0.7)).max(0.0),
                handbrake_held: (t % 7.0) < 0.3,
                ..DriverInput::for_car(car)
            }
            // Up at 1.5 s, 3 s, down at 6.5 s, every 8 s.
            .shifting(match ((t % 8.0) / dt) as usize {
                180 | 360 => 1,
                780 => -1,
                _ => 0,
            });
            car.drive(&input, dt);
            crate::sim::step_car(car, terrain, dt);
        }
    }

    #[test]
    fn a_loaded_car_drives_on_as_the_saved_one() {
        use crate::snapshot::{load, save};
        let terrain = Terrain::baked();
        let (p, yaw) = terrain.road_spawns(&crate::terrain::Spawn::DEFAULT, 1, 0.0)[0];
        let setup = CarSetup::named("vireo.1-6");
        let mut car = Car::spawn_at(setup.clone(), &terrain, p.x, p.y, yaw);
        car.drivetrain.shift_to(&car.setup.engine, 1);
        drive_about(&mut car, &terrain, 0.0, 4.0);
        let bytes = save(&car);
        // A car of the same setup somewhere else, fresh from the factory.
        let mut loaded = Car::spawn_at(setup, &terrain, p.x + 50.0, p.y, 0.0);
        assert!(load(&mut loaded, &bytes));
        assert_eq!(save(&loaded), bytes);
        drive_about(&mut car, &terrain, 4.0, 6.0);
        drive_about(&mut loaded, &terrain, 4.0, 6.0);
        assert_eq!(save(&loaded), save(&car), "the loaded car went its own way");
        assert!(car.fuel.distance > 15.0, "drove {} m", car.fuel.distance);
        println!("{} bytes", bytes.len());
    }

    #[test]
    fn a_snapshot_the_car_cant_take_is_refused() {
        use crate::snapshot::{load, save};
        let terrain = Terrain::flat();
        // Top gear loads; a gear past it (another gearbox's) doesn't, nor a cut-off state.
        let mut other = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        let top = car.setup.engine.top_gear();
        other.drivetrain.gear = top;
        assert!(load(&mut car, &save(&other)));
        other.drivetrain.gear = top + 1;
        assert!(!load(&mut car, &save(&other)));
        assert!(!load(&mut car, &save(&other)[..20]), "cut short");
        assert_eq!(
            car.drivetrain.gear, top,
            "a refused snapshot changes nothing"
        );
    }

    /// Without fuel (the overrun cut, stalled) the exhaust's λ is infinite: such a state
    /// loads like any other. (The players' games refused the server's, half loading it,
    /// whenever they coasted.)
    #[test]
    fn a_car_coasting_on_the_fuel_cut_loads() {
        use crate::snapshot::{load, save};
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        car.drivetrain.engine.exhaust_lambda = f32::INFINITY;
        let mut other = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 5.0, 0.0, 0.0);
        assert!(load(&mut other, &save(&car)));
        assert_eq!(other.drivetrain.engine.exhaust_lambda, f32::INFINITY);
        assert_eq!(save(&other), save(&car));
    }

    #[test]
    fn inputs_read_back_as_sent() {
        let input = DriverInput {
            steer: -0.123456,
            throttle: 0.7,
            brake: 1.0,
            clutch: Some(0.25),
            handbrake: None,
            handbrake_held: false,
            shifter: Some(-1),
            ignition_held: true,
            away: false,
            traction_control: false,
            abs: true,
            horn: true,
            presses: Button::ALL
                .iter()
                .fold(Counters::default(), |c, &b| c.pressed(b, b as u8 + 1)),
        }
        .pressing(Button::Park, 22);
        let sent = input.sent();
        assert!((sent.steer - input.steer).abs() < 1e-4);
        assert!((sent.throttle - 0.7).abs() < 1e-4);
        assert_eq!(sent.sent(), sent, "sent twice, the same");
        let bytes = encode(&sent).len();
        assert!(bytes <= 18, "{bytes} bytes");
        assert_eq!(sent.presses, input.presses);
        assert_eq!(sent.presses.of(Button::Park), 31, "the last counter whole");
        assert!(sent.horn);
        assert_eq!(
            DriverInput::default().sent(),
            DriverInput::default(),
            "nothing pressed"
        );
    }

    /// A throttle on keys is limited by the gear the car is in when the step's input is
    /// taken; without limits (an analogue pedal, full power held) it isn't.
    #[test]
    fn the_input_taken_limits_the_throttle_by_gear() {
        let mut wheel = WheelInput::default();
        wheel.throttle = Some(1.0);
        // (A wheel steers: the modes work the gas themselves. Not ramped, to see the limit at once.)
        wheel.steer = Some(0.0);
        wheel.throttle_keys = false;
        wheel.throttle_limits = Some(crate::input::DEFAULT_THROTTLE_BY_GEAR);
        let mut presses = Presses::default();
        let mut car = Car::spawn_at(
            CarSetup::named("vireo.1-6"),
            &Terrain::flat(),
            0.0,
            0.0,
            0.0,
        );
        let mut taken = |wheel: &WheelInput, gear| {
            car.drivetrain.gear = gear;
            DriverInput::take(wheel, &mut presses, Some(&car))
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(near(taken(&wheel, 1).throttle, 0.6));
        assert!(near(taken(&wheel, 2).throttle, 0.8));
        assert!(near(taken(&wheel, 3).throttle, 1.0));
        assert!(near(taken(&wheel, -1).throttle, 0.6));
        assert!(near(taken(&wheel, 0).throttle, 1.0));
        wheel.throttle_limits = None;
        assert!(near(taken(&wheel, 1).throttle, 1.0));
    }

    #[test]
    fn the_handbrake_parks_standing_brakes_driving_and_gas_releases_it() {
        // (on, pressed, held, throttle, speed) -> (on, pull)
        let rule = parking_brake_rule;
        // Standing, a press pulls it on; pressed again, it comes off.
        assert_eq!(rule(false, true, true, 0.0, 0.0), (true, 1.0));
        assert_eq!(rule(true, false, false, 0.0, 0.0), (true, 1.0));
        assert!(!rule(true, true, true, 0.0, 0.0).0);
        // Driving, it brakes only while held.
        assert_eq!(rule(false, true, true, 0.0, 15.0), (false, 1.0));
        assert_eq!(rule(false, false, true, 0.0, 15.0), (false, 1.0));
        assert_eq!(rule(false, false, false, 0.0, 15.0), (false, 0.0));
        // On while rolling, a press releases it.
        assert_eq!(rule(true, true, false, 0.0, 5.0), (false, 0.0));
        // Any gas releases it.
        assert_eq!(rule(true, false, false, 0.01, 0.0), (false, 0.0));
        assert_eq!(rule(true, false, false, 1.0, 0.0), (false, 0.0));
    }

    #[test]
    fn driver_aids_read_back() {
        let aids = DriverAids {
            traction_control: false,
            abs: true,
        };
        assert_eq!(DriverAids::from_text(&aids.to_text()), aids);
        // Broken and unknown lines (the gearbox mode there once was) keep the defaults.
        assert_eq!(
            DriverAids::from_text("abs maybe\ntraction_control false\nautomatic true\n"),
            aids
        );
    }

    const LEFT: [bool; 2] = [true, false];
    const RIGHT: [bool; 2] = [false, true];
    const NONE: [bool; 2] = [false; 2];
    const PRESS_LEFT: [u8; 2] = [1, 0];
    const PRESS_RIGHT: [u8; 2] = [0, 1];
    const NO_PRESS: [u8; 2] = [0; 2];

    #[test]
    fn a_side_goes_on_and_off_and_the_other_side_takes_over() {
        let mut ind = Indicators::default();
        ind.step(PRESS_LEFT, 0, 0.0, 0.0);
        assert_eq!(ind.lamps(), LEFT);
        ind.step(NO_PRESS, 0, 0.0, 0.0);
        assert_eq!(ind.lamps(), LEFT, "stays on");
        ind.step(PRESS_RIGHT, 0, 0.0, 0.0);
        assert_eq!(ind.lamps(), RIGHT, "the other side switches the first off");
        ind.step(PRESS_RIGHT, 0, 0.0, 0.0);
        assert_eq!(ind.lamps(), NONE, "pressed again, off");
    }

    #[test]
    fn hazards_flash_both_over_the_sides() {
        let mut ind = Indicators::default();
        ind.step(PRESS_LEFT, 1, 0.0, 0.0);
        assert_eq!(ind.lamps(), [true; 2]);
        ind.step(NO_PRESS, 1, 0.0, 0.0);
        assert_eq!(ind.lamps(), LEFT, "hazards off, the side is still on");
        ind.step(PRESS_LEFT, 1, 0.0, 0.0);
        assert_eq!(ind.lamps(), [true; 2]);
        ind.step(NO_PRESS, 1, 0.0, 0.0);
        assert_eq!(ind.lamps(), NONE);
    }

    /// Drives `ind` through steps of the wheel at `wheel` degrees, turning `yaw` rad
    /// each.
    fn steps(ind: &mut Indicators, n: usize, yaw: f32, wheel: f32) {
        for _ in 0..n {
            ind.step(NO_PRESS, 0, yaw, wheel);
        }
    }

    #[test]
    fn a_side_cancels_after_a_turn_its_way_once_the_wheel_is_back() {
        let degree = 1f32.to_radians();
        // Turning right at a junction: 90° of heading with the wheel at 120°.
        let mut ind = Indicators::default();
        ind.step(PRESS_RIGHT, 0, 0.0, 0.0);
        steps(&mut ind, 90, -degree, -120.0);
        assert_eq!(ind.lamps(), RIGHT, "on while the wheel is still turned");
        steps(&mut ind, 1, -degree, -40.0);
        assert_eq!(ind.lamps(), RIGHT, "on while the wheel comes back");
        steps(&mut ind, 1, 0.0, -10.0);
        assert_eq!(ind.lamps(), NONE, "off near the middle");
        // A wide bend: 35° of heading with the wheel at only 30° cancels too.
        ind.step(PRESS_LEFT, 0, 0.0, 0.0);
        steps(&mut ind, 35, degree, 30.0);
        steps(&mut ind, 1, 0.0, 5.0);
        assert_eq!(ind.lamps(), NONE);
        // The wheel to lock and back standing still (no heading) cancels.
        ind.step(PRESS_LEFT, 0, 0.0, 0.0);
        steps(&mut ind, 1, 0.0, 270.0);
        steps(&mut ind, 1, 0.0, 0.0);
        assert_eq!(ind.lamps(), NONE);
    }

    #[test]
    fn a_side_stays_on_through_a_lane_change_and_a_turn_the_other_way() {
        let degree = 1f32.to_radians();
        // A lane change to the left: a little heading out and back, the wheel at 30°.
        let mut ind = Indicators::default();
        ind.step(PRESS_LEFT, 0, 0.0, 0.0);
        steps(&mut ind, 8, degree, 30.0);
        steps(&mut ind, 8, -degree, -30.0);
        steps(&mut ind, 1, 0.0, 0.0);
        assert_eq!(ind.lamps(), LEFT);
        // A bend the other way.
        steps(&mut ind, 60, -degree, -100.0);
        steps(&mut ind, 1, 0.0, 0.0);
        assert_eq!(ind.lamps(), LEFT);
        // Waiting to turn, the wheel straight.
        steps(&mut ind, 500, 0.0, 0.0);
        assert_eq!(ind.lamps(), LEFT);
    }

    /// The horn sounds while its button is held, travels in the car's state and its
    /// lamps' bits; without a horn in the slot nothing sounds; away from the wheel, none.
    #[test]
    fn the_horn_sounds_while_held_and_only_with_a_horn() {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        let honk = DriverInput {
            horn: true,
            ..default()
        };
        car.drive(&honk, crate::sim::STEP);
        let lamps = crate::looks::Lamps::of(&car);
        assert!(lamps.horn);
        assert!(crate::looks::Lamps::from_bits(lamps.bits()).horn);
        let mut other = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 5.0, 0.0, 0.0);
        assert!(crate::snapshot::load(
            &mut other,
            &crate::snapshot::save(&car)
        ));
        assert!(other.controls.horn, "in the snapshot");
        car.drive(&honk, crate::sim::STEP);
        assert!(car.controls.horn, "held on");
        car.drive(&DriverInput::default(), crate::sim::STEP);
        assert!(!crate::looks::Lamps::of(&car).horn, "let go");
        car.drive(&honk, crate::sim::STEP);
        car.drive(
            &DriverInput {
                away: true,
                horn: true,
                ..default()
            },
            crate::sim::STEP,
        );
        assert!(!car.controls.horn, "nobody at the wheel");
        // The horn taken off: silent.
        let catalogue = car.setup.build.catalogue.clone();
        let mut tree = car.setup.car.clone();
        let slots = tree.def(&catalogue).slots.clone();
        for (slot, place) in slots.iter().zip(&mut tree.slots) {
            if slot.kind == crate::items::Kind::Horn {
                *place = None;
            }
        }
        let setup = CarSetup::looked_at(&catalogue, &tree, &[]).expect("a car");
        assert_eq!(crate::items::Horn::of(&catalogue, &setup.car), None);
        let mut bare = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
        bare.drive(&honk, crate::sim::STEP);
        assert!(!crate::looks::Lamps::of(&bare).horn);
    }

    #[test]
    fn the_driver_works_the_indicators_and_the_lamps_show_them() {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        let mut counters = Counters::default();
        let drive = |car: &mut Car, counters: Counters, steer: f32, away: bool| {
            let input = DriverInput {
                presses: counters,
                steer,
                away,
                ..default()
            };
            car.drive(&input, crate::sim::STEP);
        };
        drive(&mut car, counters, 0.0, false);
        counters.press(Button::IndicateLeft);
        drive(&mut car, counters, 0.0, false);
        assert_eq!(crate::looks::Lamps::of(&car).indicators, LEFT);
        // The same counters again (a step driven twice, a late input): no press.
        drive(&mut car, counters, 0.0, false);
        assert_eq!(car.controls.indicators.lamps(), LEFT);
        // The wheel to full lock and back, standing: the stalk cancels.
        for _ in 0..200 {
            drive(&mut car, counters, 1.0, false);
        }
        assert_eq!(car.controls.indicators.lamps(), LEFT, "on at lock");
        for _ in 0..200 {
            drive(&mut car, counters, 0.0, false);
        }
        let lamps = car.controls.indicators.lamps();
        assert_eq!(lamps, NONE, "off back in the middle");
        // Hazards survive the driver being away, and travel in the car's state.
        counters.press(Button::Hazards);
        drive(&mut car, counters, 0.0, false);
        drive(&mut car, counters, 0.0, true);
        drive(&mut car, counters, 0.0, false);
        let mut other = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 5.0, 0.0, 0.0);
        let state = crate::snapshot::save(&car);
        assert!(crate::snapshot::load(&mut other, &state));
        assert_eq!(crate::looks::Lamps::of(&other).indicators, [true; 2]);
    }

    /// The counters: a press counts once however often its input is driven, older inputs
    /// after newer ones count nothing, they wrap, a car new to the driver takes them up as
    /// they are, and a car's taken-up counters travel in its state.
    #[test]
    fn presses_count_once() {
        let mut seen = None;
        let mut counters = Counters::default();
        assert_eq!(counters.count(&mut seen), Pressed::default(), "none yet");
        counters.press(Button::ShiftUp);
        counters.press(Button::ShiftUp);
        counters.press(Button::Reset);
        let pressed = counters.count(&mut seen);
        assert_eq!((pressed.shift(), pressed.of(Button::Reset)), (2, 1));
        assert_eq!(counters.count(&mut seen), Pressed::default(), "again: none");
        // Older inputs again after newer ones: nothing, and the newer ones nothing again.
        let older = counters;
        counters.press(Button::ShiftDown);
        assert_eq!(counters.count(&mut seen).shift(), -1);
        assert_eq!(older.count(&mut seen), Pressed::default());
        assert_eq!(counters.count(&mut seen), Pressed::default());
        // A counter behind isn't taken up; one ahead in the same input still counts.
        let mixed = older.pressed(Button::Park, 1);
        assert_eq!(mixed.count(&mut seen).of(Button::Park), 1);
        assert_eq!(mixed.count(&mut seen), Pressed::default());
        // The counters wrap.
        let mut wrapped = Counters::default();
        for _ in 0..=COUNTER {
            wrapped.press(Button::Park);
        }
        assert_eq!(wrapped, Counters::default());
        let mut seen = Some(Counters::default().pressed(Button::Park, COUNTER as u8));
        let pressed = Counters::default()
            .pressed(Button::Park, 2)
            .count(&mut seen);
        assert_eq!(pressed.of(Button::Park), 3, "counted past the wrap");
        // Every button through a car: once each, however often the step is driven.
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        car.drive(&DriverInput::for_car(&car), crate::sim::STEP);
        let gear = car.drivetrain.selected_gear();
        let input = DriverInput::for_car(&car)
            .shifting(1)
            .pressing(Button::IndicateRight, 1)
            .pressing(Button::Handbrake, 1);
        let parked = car.parking_brake;
        assert!(car.pressed(&input).any(Button::Handbrake), "seen ahead");
        for _ in 0..3 {
            car.drive(&input, crate::sim::STEP);
        }
        assert_eq!(car.drivetrain.selected_gear(), gear + 1);
        assert_eq!(car.controls.indicators.sides, RIGHT);
        assert_eq!(car.parking_brake, !parked);
        assert_eq!(car.pressed(&input), Pressed::default(), "taken up");
        // A car loaded from its state has them taken up as the saved one did.
        let mut other = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 5.0, 0.0, 0.0);
        assert!(crate::snapshot::load(
            &mut other,
            &crate::snapshot::save(&car)
        ));
        assert_eq!(other.controls.counted, car.controls.counted);
        // A player's car new to the driver (none taken up) takes up the counters as they
        // are, pressing nothing.
        let mut new = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 5.0, 0.0, 0.0);
        new.controls.counted = None;
        let new_gear = new.drivetrain.selected_gear();
        new.drive(&input, crate::sim::STEP);
        assert_eq!(new.drivetrain.selected_gear(), new_gear);
        assert_eq!(new.controls.indicators.lamps(), NONE);
        // Presses while nobody's at the wheel count for nothing, then or after.
        let away = DriverInput {
            away: true,
            ..input.shifting(1)
        };
        car.drive(&away, crate::sim::STEP);
        let back = DriverInput {
            away: false,
            ..away
        };
        car.drive(&back, crate::sim::STEP);
        assert_eq!(car.drivetrain.selected_gear(), gear + 1);
    }
}

/// Cars built of other parts than the stock ones, for tests.
#[cfg(test)]
pub mod tests_with_parts {
    use super::*;
    use crate::catalogue::Catalogue;

    /// The built-in catalogue's stock 1.6 with its tree changed by `change` (and its build
    /// as the tree resolves to, changed by `tweak`).
    pub fn changed(
        change: impl FnOnce(&Catalogue, &mut Item),
        tweak: impl FnOnce(&mut CarBuild),
    ) -> CarSetup {
        changed_in(&crate::catalogue::builtin(), change, tweak)
    }

    /// `changed`, of `catalogue`'s stock 1.6.
    pub fn changed_in(
        catalogue: &crate::catalogue::Shared,
        change: impl FnOnce(&Catalogue, &mut Item),
        tweak: impl FnOnce(&mut CarBuild),
    ) -> CarSetup {
        let stock = CarSetup::of_trim(catalogue, "vireo.1-6").unwrap();
        let catalogue = stock.build.catalogue.clone();
        let mut car = stock.car.clone();
        change(&catalogue, &mut car);
        let (mut build, parts) = car.resolve(&catalogue).expect("a car");
        tweak(&mut build);
        let car = crate::items::assemble(&catalogue, Some(&car), &build, &parts).expect("a car");
        let (build, parts) = car.resolve(&catalogue).expect("a car");
        CarSetup::with_car(build, parts, stock.engine.build.clone(), car)
    }

    /// The definition with the id `id`.
    pub fn def(catalogue: &Catalogue, id: &str) -> usize {
        crate::items::by_id(catalogue, id).unwrap_or_else(|| panic!("no part {id}"))
    }

    /// `car` with a new part `id` (none: nothing) in every slot called one of `slots`,
    /// wherever it is in the tree (a door's "Mirror", a hub's "Wheel, front left").
    pub fn fit(catalogue: &Catalogue, car: &mut Item, slots: &[&str], id: Option<&str>) {
        fn walk(
            catalogue: &Catalogue,
            (item, path): (&mut Item, &[u8]),
            called: &dyn Fn(&str, &[u8]) -> bool,
            id: Option<&str>,
        ) -> bool {
            let names = item.def(catalogue).slots.clone();
            let mut any = false;
            for (n, (slot, place)) in names.iter().zip(&mut item.slots).enumerate() {
                let path = [path, &[n as u8]].concat();
                if called(&slot.name, &path) {
                    *place = id.map(|id| Item::new(catalogue, def(catalogue, id), 0));
                    any = true;
                } else if let Some(child) = place {
                    any |= walk(catalogue, (child, &path), called, id);
                }
            }
            any
        }
        let was = car.clone();
        let called = |name: &str, path: &[u8]| {
            let whole = crate::items::slot_name(catalogue, &was, path);
            slots.contains(&name) || whole.is_some_and(|name| slots.contains(&name.as_str()))
        };
        let any = walk(catalogue, (car, &[]), &called, id);
        assert!(any, "no slot {slots:?}");
    }

    /// A car on flat ground at rest after `seconds` with the brakes on.
    pub fn settled(setup: CarSetup, seconds: f32) -> Car {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
        car.controls.brake = 1.0;
        for _ in 0..(seconds / crate::sim::STEP) as usize {
            crate::sim::step_car(&mut car, &terrain, crate::sim::STEP);
        }
        car
    }

    /// The built-in catalogue with aero parts for the 1.6 the factory doesn't fit (made for
    /// the tests): a front lip and a diffuser working the ground (`vireo.front-lip`,
    /// `vireo.diffuser`), and a tall rear wing set at alignment shops (`vireo.wing`).
    pub fn with_aero() -> crate::catalogue::Shared {
        use crate::catalogue::items::test_part;
        use crate::items::{Aero, Does, Panel};
        let aero = |drag, downforce, ground, wing| {
            Does::Body(Aero {
                drag,
                downforce,
                ground,
                wing,
                openings: [0.0; 2],
            })
        };
        crate::catalogue::with_parts(vec![
            test_part(
                "vireo.front-lip",
                "Front lip",
                Kind::Body(Panel::FrontLip),
                aero(0.01, [0.1, 0.0], 0.06, false),
                Some("vireo.front-lip"),
                2.0,
                Vec::new(),
            ),
            test_part(
                "vireo.diffuser",
                "Diffuser",
                Kind::Body(Panel::Diffuser),
                aero(-0.006, [0.0, 0.08], 0.05, false),
                Some("vireo.diffuser"),
                3.0,
                Vec::new(),
            ),
            test_part(
                "vireo.wing",
                "Rear wing",
                Kind::Body(Panel::RearSpoiler),
                aero(0.05, [0.0, 0.32], 0.0, true),
                Some("vireo.rear-spoiler"),
                6.0,
                crate::items::wing_knobs(0.0, 16.0, 6.0),
            ),
        ])
    }

    #[test]
    fn the_ground_effect_grows_as_the_body_comes_nearer_the_ground() {
        let stock = CarSetup::named("vireo.1-6");
        assert_eq!(stock.downforce([0.03, 0.03]), [0.0, 0.0]);
        let aero = changed_in(
            &with_aero(),
            |catalogue, car| {
                fit(catalogue, car, &["Front lip"], Some("vireo.front-lip"));
                fit(catalogue, car, &["Diffuser"], Some("vireo.diffuser"));
            },
            |_| {},
        );
        let [front, rear] = aero.downforce([0.0, 0.0]);
        assert!(front > 0.05 && rear > 0.05, "{front} {rear}");
        let lower = aero.downforce([0.03, 0.03]);
        let higher = aero.downforce([-0.03, -0.03]);
        assert!(lower[0] > front && lower[1] > rear && higher[0] < front);
        // Pitched nose down, the front gains and the rear loses.
        let pitched = aero.downforce([0.02, -0.02]);
        assert!(pitched[0] > front && pitched[1] < rear);
        // Not without end: the flow stalls.
        assert!(aero.downforce([0.5, 0.5])[0] < 2.0 * front);
    }

    #[test]
    fn lowered_springs_lower_the_body() {
        // (On coilovers, whose perches turned down 40 mm at the wheel, about 28 at the springs,
        // take the car from its design height to where they're delivered.)
        let track = |height: f32| {
            let setup = changed_in(
                &crate::catalogue::with_every_variant(),
                crate::catalogue::on_track_springs,
                |build| build.perches = [Some((height + 40.0) * 0.67); 2],
            );
            for axle in [&setup.front, &setup.rear] {
                let stands = -1000.0 * axle.stands;
                assert!((stands - height).abs() < 2.0, "{stands} for {height}");
            }
            setup
        };
        let (design, low) = (settled(track(0.0), 3.0), settled(track(-40.0), 3.0));
        for (a, b) in design.corners.iter().zip(&low.corners) {
            let lowered = b.travel - a.travel;
            assert!((0.03..0.05).contains(&lowered), "{lowered} m");
        }
        assert!(low.body.position.y < design.body.position.y - 0.03);
    }

    #[test]
    fn a_steeper_wing_pushes_the_rear_down_at_speed() {
        let terrain = Terrain::flat();
        let rear_travel = |angle: f32| {
            let setup = changed_in(
                &with_aero(),
                |catalogue, car| fit(catalogue, car, &["Roof spoiler"], Some("vireo.wing")),
                |build| build.wing = angle,
            );
            let mut car = Car::spawn_at(setup, &terrain, 0.0, 400.0, 0.0);
            car.drivetrain.neutral();
            car.parking_brake = false;
            let speed = 50.0;
            car.rolling(speed);
            for _ in 0..120 {
                crate::sim::step_car(&mut car, &terrain, crate::sim::STEP);
            }
            (car.corners[2].travel + car.corners[3].travel) / 2.0
        };
        let (flat, steep) = (rear_travel(0.0), rear_travel(16.0));
        assert!(steep > flat + 0.002, "{flat} {steep}");
        // And it costs drag.
        let drag = |angle: f32| {
            changed_in(
                &with_aero(),
                |catalogue, car| fit(catalogue, car, &["Roof spoiler"], Some("vireo.wing")),
                |build| build.wing = angle,
            )
            .drag_area
        };
        assert!(drag(16.0) > drag(0.0));
    }

    #[test]
    fn missing_body_parts_add_drag_and_mirrors_take_it() {
        let stock = CarSetup::named("vireo.1-6").drag_area;
        let without = |slots: &'static [&'static str]| {
            changed(|catalogue, car| fit(catalogue, car, slots, None), |_| {}).drag_area
        };
        assert!(without(&["Mirror"]) < stock);
        assert!(without(&["Bonnet"]) > stock + 0.02);
        assert!(without(&["Left door", "Right door"]) > stock);
    }

    #[test]
    fn brakes_fade_under_repeated_stops_and_their_pads_wear() {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
        car.drivetrain.neutral();
        car.parking_brake = false;
        // Stops from 30 m/s to 10 m/s, one after another: how far each takes.
        let mut stops = Vec::new();
        for _ in 0..12 {
            car.body.position = Vec3::new(0.0, car.body.position.y, 300.0);
            car.rolling(30.0);
            car.controls.brake = 1.0;
            let start = car.body.position;
            while car.forward_speed() > 10.0 {
                crate::sim::step_car(&mut car, &terrain, crate::sim::STEP);
            }
            stops.push(car.body.position.distance(start));
        }
        let (first, last) = (stops[0], stops[stops.len() - 1]);
        let hot = car.corners[0].brake.temperature;
        assert!(last > first * 1.15, "{stops:?}, {hot} K");
        assert!(car.corners[0].brake.wear > 0.0);
        // The front brakes do most of it.
        assert!(car.corners[0].brake.temperature > car.corners[2].brake.temperature);
    }

    #[test]
    fn the_driver_weighs_on_the_drivers_side() {
        let catalogue = crate::catalogue::builtin();
        let terrain = Terrain::flat();
        let run = |car: &mut Car, seconds: f32| {
            for _ in 0..(seconds / crate::sim::STEP) as usize {
                crate::sim::step_car(car, &terrain, crate::sim::STEP);
            }
        };
        for name in ["Vireo", "Harlow", "Merrow", "Bothy", "Corwin"] {
            let setup = CarSetup::factory(catalogue.find_chassis(name).unwrap(), 0);
            let litres = setup.tank.litres;
            let (mass, expected) = (setup.mass_with(litres), setup.corner_loads(litres));
            assert!((setup.kerb_mass_with(litres) + DRIVER_MASS - mass).abs() < 1e-3);
            assert!((expected.iter().sum::<f32>() - mass).abs() < 0.01, "{name}");
            // Braked, it stands still: no creeping, no turning.
            let mut car = settled(setup, 3.0);
            let (at, facing) = (car.body.position, heading(car.body.rotation));
            run(&mut car, 2.0);
            let moved = (car.body.position - at).xz().length();
            assert!(moved < 0.001, "{name}: crept {moved} m");
            let turned = (heading(car.body.rotation) - facing).abs();
            assert!(turned < 1e-4, "{name}: turned {turned} rad");
            // Weighed rolling free, as cars are (brakes bind the wheels and the springs).
            (car.controls.brake, car.parking_brake) = (0.0, false);
            car.drivetrain.neutral();
            run(&mut car, 2.0);
            let steps = (1.0 / crate::sim::STEP) as usize;
            let mut loads = [0.0; 4];
            for _ in 0..steps {
                crate::sim::step_car(&mut car, &terrain, crate::sim::STEP);
                for (load, corner) in loads.iter_mut().zip(&car.corners) {
                    let now = corner.contact.as_ref().map_or(0.0, |contact| contact.load);
                    *load += now / 9.81 / steps as f32;
                }
            }
            let lean = maths::asin((car.body.rotation * Vec3::X).y).to_degrees();
            println!(
                "{name}: {mass:.0} kg, measured {loads:.1?}, worked out {expected:.1?}, \
                 leaning {lean:.2} degrees towards the driver"
            );
            // The tires carry the car and its driver, the driver's side (left) more, as
            // `corner_loads` says.
            let sum: f32 = loads.iter().sum();
            assert!(
                (sum - mass).abs() < 0.005 * mass,
                "{name}: {sum} kg of {mass}"
            );
            let across = loads[0] + loads[2] - loads[1] - loads[3];
            assert!((20.0..45.0).contains(&across), "{name}: {across} kg");
            assert!((0.1..1.0).contains(&lean), "{name}: {lean}");
            for (load, expected) in loads.iter().zip(expected) {
                assert!(
                    (load - expected).abs() < 4.0,
                    "{name}: {loads:?} {expected:?}"
                );
            }
        }
    }

    #[test]
    fn seats_taken_out_or_lighter_save_weight() {
        let mass = |setup: &CarSetup| setup.kerb_mass_with(0.0);
        let stock = CarSetup::named("vireo.1-6");
        let stripped = changed(
            |catalogue, car| fit(catalogue, car, &["Passenger seat", "Rear bench"], None),
            |_| {},
        );
        assert!((mass(&stock) - mass(&stripped) - 34.0).abs() < 0.01);
        // A bucket on its bracket, in the car there's one made for.
        let own = CarSetup::named("harlow.5-0");
        let mut car = own.car.clone();
        let catalogue = &own.build.catalogue;
        fit(
            catalogue,
            &mut car,
            &["Driver's seat"],
            Some("harlow.seat-bracket"),
        );
        fit(catalogue, &mut car, &["Seat"], Some("seat.bucket"));
        let bucket = CarSetup::looked_at(catalogue, &car, &[]).unwrap();
        assert!((mass(&own) - mass(&bucket) - 10.0).abs() < 0.01);
        // Taking the rear bench out moves the balance forward.
        assert!(stripped.kerb_front_weight_with(0.0) > stock.kerb_front_weight_with(0.0));
    }
}
