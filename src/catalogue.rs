//! What cars and parts there are: chassis, gearboxes, clutches, paints,
//! tire compounds, engine families with their factory versions, and the engine parts by
//! slot. The server decides it and tells every player on joining; the game's code knows
//! no car by itself, only how to build and simulate whatever a catalogue describes.
//!
//! A car refers to its catalogue (`CarBuild::catalogue`, `Parts::catalogue`) and to the
//! entries in it by their place, which is also how they go over the network: both ends
//! have the same catalogue.
//!
//! The server reads it from files (`load`: the repo's `catalogue/`, or the folder it's
//! given). None of that is in the packaged game or the web build: they only ever join a
//! server, so they have no use for it, and leaving it out shows that the game's code needs
//! no catalogue of its own.

use std::sync::Arc;

use crate::chassis::{Chassis, Gearbox};
use crate::physics::drivetrain::Coupler;
use crate::physics::engine::families::Family;
use crate::physics::engine::parts::Slot;
use crate::physics::tire::Compound;

#[cfg(any(test, server))]
mod chassis;
#[cfg(any(test, server))]
mod engines;
#[cfg(any(test, server))]
mod files;
#[cfg(any(test, server))]
mod geometry;
#[cfg(any(test, server))]
pub mod items;
#[cfg(any(test, server))]
mod load;
#[cfg(any(test, server))]
pub mod models;
/// None in a game built without the server's side (the web's, the packaged one), which has no
/// built-in catalogue.
#[cfg(not(any(test, server)))]
pub mod models {
    pub fn text(_: u64) -> Option<&'static str> {
        None
    }
    /// (No traffic is driven on the web: no rig is made there.)
    pub fn fingerprint(_: &str) -> u64 {
        0
    }
}
#[cfg(test)]
mod fixtures;
#[cfg(any(test, server))]
pub(crate) mod panels;
#[cfg(any(test, server))]
mod parts;
#[cfg(any(test, server))]
mod roles;
#[cfg(any(test, server))]
mod trims;
#[cfg(test)]
mod tuning;
mod wire;

#[cfg(server)]
pub use load::{load, message};
#[cfg(editors)]
pub use {
    files::File,
    load::{Opened, folder, open},
};

/// The built-in catalogue's engine slots for the intercooler, the radiator and the diverter
/// valve (in the car; the game's fitting dialogs need them too).
pub const INTERCOOLER: usize = 11;
/// And for the throttle body and the supercharger.
pub const THROTTLE_BODY: usize = 8;
pub const SUPERCHARGER: usize = 10;
pub const RADIATOR: usize = 12;
/// Its slot for the flywheel, which the clutch is on.
pub const FLYWHEEL: usize = 13;
pub const DIVERTER: usize = 16;
/// And the injectors.
pub const INJECTORS: usize = 17;
/// And for a header's exhaust gas temperature probe.
pub const EGT_PROBE: usize = 20;
/// And for the intake pressure sensor (on the engine).
pub const MAP_SENSOR: usize = 21;
/// And for the boost control solenoid (there too).
#[cfg(any(test, server))]
pub const BOOST_CONTROL: usize = 22;
/// And for direct injection, on a head with bores for it: the injectors, and their pump.
pub const DIRECT_INJECTORS: usize = 23;
pub const HIGH_PRESSURE_PUMP: usize = 24;
/// And for the flex fuel sensor (on the engine, in its fuel line).
#[cfg(any(test, server))]
pub const FLEX_SENSOR: usize = 25;
#[cfg(test)]
pub use items::HEAD_SLOTS;
#[cfg(any(test, server))]
pub use parts::{
    CONNECTING_RODS, CRANKSHAFT, HEAD_GASKET, INTAKE_MANIFOLD, KNOCK_SENSOR, PISTONS, ROOTS_BLOWER,
    TURBO,
};
#[cfg(test)]
pub use tuning::{
    BLOWER_MANIFOLD, FORGED_PISTONS, FORGED_RODS, LARGE_INTERCOOLER, NO_DIVERTER, NO_INTERCOOLER,
    forged, injectors_part,
};

/// The built-in catalogue's slots for turbos (on the exhaust manifold's mounts) and for a
/// supercharger, and the Roots blower (found by these names: `car.rs`'s masses, the
/// engine's missing parts' words).
pub const TURBO_SLOT: &str = "Turbo";
pub const SUPERCHARGER_SLOT: &str = "Supercharger";
pub const ROOTS: &str = "Roots blower";

/// A catalogue shared by the cars built from it.
pub type Shared = Arc<Catalogue>;

#[derive(Clone, Default)]
pub struct Catalogue {
    /// The companies that make the cars and parts.
    pub makers: Vec<Maker>,
    pub chassis: Vec<Chassis>,
    pub gearboxes: Vec<Gearbox>,
    pub clutches: Vec<Clutch>,
    /// The paint shops' (`Paint::shop`) and the dull ones cars leave the factory in.
    pub paints: Vec<Paint>,
    pub compounds: Vec<TireCompound>,
    pub designs: Vec<WheelDesign>,
    pub families: Vec<Family>,
    /// The kinds of engine part, each with the parts there are of it.
    pub slots: Vec<Slot>,
    /// The trim a player starts in (its place in `trims`).
    pub start: usize,
    /// The ECUs there are (each version's factory one its preset's).
    pub ecus: Vec<EcuDef>,
    /// Every part there is (see `items`), and the stock cars built of them.
    pub defs: Vec<crate::items::PartDef>,
    pub trims: Vec<crate::items::Trim>,
    /// Parts sold as one, put together as the factory does (the factory engines).
    pub assemblies: Vec<crate::items::Assembly>,
    /// The kinds of shop that work on parts, by their words.
    pub shops: Vec<Arc<crate::shops::PartsShop>>,
    /// The parts' geometry, by their places in `defs`: only the server's, no part of what it
    /// sends nor of the fingerprint.
    #[cfg(any(test, server))]
    pub geometry: crate::geometry::fit::Geometries,
    /// Tells catalogues apart: two with the same fingerprint are the same.
    fingerprint: u64,
}

/// An ECU: what it can do (`EcuModel`) and, if it's a factory's, the tune it comes with (the
/// factory's for the engine version `factory`, whatever engine it's fitted to).
#[derive(Clone, Debug, PartialEq)]
pub struct EcuDef {
    /// Stable, for saved cars and items: e.g. `ecu.b16`.
    pub id: String,
    pub name: String,
    pub model: crate::physics::engine::ecu::EcuModel,
    pub factory: Option<String>,
    pub tune: Option<crate::physics::engine::ecu::Ecu>,
}

/// A clutch, a torque converter or a dual clutch, for an engine's flywheel.
#[derive(Clone, Debug, PartialEq)]
pub struct Clutch {
    /// Its part's (`clutch.b-series`).
    pub id: String,
    pub name: String,
    /// The gearbox input shaft it goes on (`Gearbox::splines`), and how wide it is (mm).
    pub splines: String,
    pub diameter: f32,
    pub does: Coupler,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    /// Stable, for saved cars and the files: e.g. `signal-red`.
    pub id: String,
    pub name: String,
    /// sRGB.
    pub color: [f32; 3],
    /// Paint shops have it (else it's one cars leave the factory in).
    pub shop: bool,
}

/// A company that makes cars or parts: its id, neutral (`cars-everyday`), and its name,
/// made up.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Maker {
    /// The file's name (`makers/<id>.ron`).
    #[cfg_attr(any(test, server), serde(skip))]
    pub id: String,
    pub name: String,
    pub kinds: Vec<MakerKind>,
    /// How dear its things are, from 1 to 5, if that's said.
    #[cfg_attr(any(test, server), serde(default))]
    pub price_level: Option<u8>,
    /// Where it's from (made up), if that's said.
    #[cfg_attr(any(test, server), serde(default))]
    pub origin: Option<String>,
}

/// What a maker does: one or several of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum MakerKind {
    /// Whole cars.
    Cars,
    /// Parts the car makers fit.
    Supplier,
    /// Parts people buy for their cars.
    Aftermarket,
}

impl MakerKind {
    pub const ALL: [MakerKind; 3] = [MakerKind::Cars, MakerKind::Supplier, MakerKind::Aftermarket];
}

/// A rim's design (each rim product's own): what its `Does::Rim` and a `Wheel` go by.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelDesign {
    /// The rim's (`vireo.rim.steel`).
    pub id: String,
    pub name: String,
    pub material: crate::wheels::Material,
    pub look: crate::rims::RimLook,
}

/// A tire's compound as it's offered, and its rubber: each tire product has its own.
#[derive(Clone, Debug, PartialEq)]
pub struct TireCompound {
    /// The tire's (`tire.street`).
    pub id: String,
    /// What it's made for, and how it's built.
    pub category: crate::wheels::Category,
    pub construction: crate::wheels::Construction,
    pub name: String,
    pub about: String,
    pub rubber: Compound,
}

impl Catalogue {
    /// Works the fingerprint out again, after a change.
    pub fn rehash(&mut self) {
        self.fingerprint = self.hash();
    }

    /// FNV-1a over everything in it.
    fn hash(&self) -> u64 {
        let text = format!(
            "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}{}{:?}{:?}{:?}{:?}{:?}",
            self.makers,
            self.chassis,
            self.gearboxes,
            self.clutches,
            self.paints,
            self.compounds,
            self.designs,
            self.families,
            self.slots,
            self.start,
            self.ecus,
            self.defs,
            self.trims,
            self.assemblies,
            self.shops
        );
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// The paints the paint shops have (in `paints`).
    pub fn shop_paints(&self) -> Vec<usize> {
        (0..self.paints.len())
            .filter(|&paint| self.paints[paint].shop)
            .collect()
    }

    /// The paints cars leave the factory in (in `paints`): the others.
    pub fn factory_paints(&self) -> Vec<usize> {
        (0..self.paints.len())
            .filter(|&paint| !self.paints[paint].shop)
            .collect()
    }

    /// The family and version of the engine with the factory code `code`.
    pub fn find_engine(&self, code: &str) -> Option<(usize, usize)> {
        self.families.iter().enumerate().find_map(|(f, family)| {
            let version = family.versions.iter().position(|v| v.code == code)?;
            Some((f, version))
        })
    }

    /// The chassis called `name`.
    #[cfg(test)]
    pub fn find_chassis(&self, name: &str) -> Option<usize> {
        self.chassis.iter().position(|chassis| chassis.name == name)
    }

    /// The families of the engines the factory offers in `chassis`.
    pub fn factory_families<'a>(&'a self, chassis: &'a Chassis) -> impl Iterator<Item = usize> {
        (chassis.engines.iter()).filter_map(|code| Some(self.find_engine(code)?.0))
    }

    /// The gearboxes that suit `chassis`' layout (in `gearboxes`).
    #[cfg(test)]
    pub fn gearboxes_for(&self, chassis: &Chassis) -> impl Iterator<Item = usize> {
        let kind = self.gearboxes[chassis.gearbox].kind;
        (0..self.gearboxes.len()).filter(move |&gearbox| self.gearboxes[gearbox].kind == kind)
    }

    /// Whether `gearbox` bolts to an engine of `family`: their bellhousings have the same
    /// pattern.
    pub fn bolts(&self, gearbox: usize, family: usize) -> bool {
        self.gearboxes[gearbox].bellhousing == self.families[family].bellhousing
    }
}

impl PartialEq for Catalogue {
    fn eq(&self, other: &Self) -> bool {
        self.fingerprint == other.fingerprint
    }
}

impl std::fmt::Debug for Catalogue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Catalogue({:016x})", self.fingerprint)
    }
}

/// The repo's catalogue (`catalogue/`), read once for all the tests.
#[cfg(test)]
pub fn builtin() -> Shared {
    use std::sync::LazyLock;
    static BUILTIN: LazyLock<Shared> = LazyLock::new(|| Arc::new(load::repo()));
    BUILTIN.clone()
}

/// The built-in catalogue with parts made for every entry of its lists of hardware (engine
/// parts, manifolds, ECUs) besides the factory's, tires and rims in every size, and the parts in `testdata/parts`: for tests of what the
/// physics does with hardware the factory doesn't fit.
#[cfg(test)]
pub fn with_every_variant() -> Shared {
    use std::sync::LazyLock;
    static EVERY: LazyLock<Shared> = LazyLock::new(|| Arc::new(load::repo_with_every_variant()));
    EVERY.clone()
}

/// The place of the chassis called `name` in the built-in catalogue (and in those made from
/// it).
#[cfg(test)]
pub fn car(name: &str) -> usize {
    (builtin().find_chassis(name)).unwrap_or_else(|| panic!("no chassis {name}"))
}

/// `catalogue`'s trim `id`.
#[cfg(test)]
pub fn trim<'a>(catalogue: &'a Catalogue, id: &str) -> &'a crate::items::Trim {
    (catalogue.trims.iter().find(|trim| trim.id == id)).unwrap_or_else(|| panic!("no trim {id}"))
}

/// The place in the catalogue's `compounds` of the tire `tire.<name>` (`builtin`'s, and
/// `with_every_variant`'s, which has the touring tire besides): for tests of the physics.
#[cfg(test)]
pub fn tire(name: &str) -> usize {
    let id = format!("tire.{name}");
    (with_every_variant().compounds.iter())
        .position(|compound| compound.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

/// The camber and caster plates there are.
#[cfg(test)]
pub fn plates() -> crate::chassis::Plates {
    (builtin().defs.iter())
        .find_map(|def| match def.does {
            crate::items::Does::TopMounts(plates) => plates,
            _ => None,
        })
        .expect("camber and caster plates")
}

/// Puts the coilovers and springs the tests have for `car`'s chassis (`testdata/parts`:
/// `<car>.damper.front-track`) on every corner of `car`, a car's tree of `with_every_variant`, and
/// aligns it for them. None for a Harlow, which has its own from the factory, nor a formula car.
#[cfg(test)]
pub fn on_track_springs(catalogue: &Catalogue, car: &mut crate::items::Item) {
    use crate::items::{Does, Item, Kind, by_id};
    let shell = car.def(catalogue).clone();
    let Does::Chassis(chassis) = shell.does else {
        panic!("no car");
    };
    let name = shell.id.as_str();
    let new = |id: String, variant: String| {
        let def = by_id(catalogue, &id).unwrap_or_else(|| panic!("no {id}"));
        let mut item = Item::new(catalogue, def, 0);
        item.variant = (item.def(catalogue).variants.iter())
            .position(|made| made.name == variant)
            .unwrap_or_else(|| panic!("no {id} in {variant}"));
        item
    };
    let mut counts = [0; 3];
    for (slot, place) in shell.slots.iter().zip(&mut car.slots) {
        let kind = match slot.kind {
            Kind::Spring => 0,
            Kind::Damper => 1,
            Kind::Knuckle => 2,
            _ => continue,
        };
        let axle = counts[kind] / 2;
        counts[kind] += 1;
        let end = ["front", "rear"][axle];
        match kind {
            0 => {
                let own = format!("{name}.spring.{end}-track");
                let id = match by_id(catalogue, &own) {
                    Some(_) => own,
                    None => "coilover-spring.track".into(),
                };
                *place = Some(new(id, format!("{name} {end}")));
            }
            1 => *place = Some(new(format!("{name}.damper.{end}-track"), "Track".into())),
            _ => {
                let camber = catalogue.chassis[chassis].camber[axle] - 1.8;
                if let Some(knuckle) = place {
                    knuckle.knobs[0] = camber;
                }
            }
        }
    }
}

/// The place of the clutch `clutch.<name>` in the catalogue's `clutches` (`builtin`'s, and
/// `with_every_variant`'s, which has more after it).
#[cfg(test)]
pub fn clutch(name: &str) -> usize {
    let id = format!("clutch.{name}");
    (with_every_variant().clutches.iter())
        .position(|clutch| clutch.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

/// The built-in catalogue with `parts` added (made for tests: `items::test_part`).
#[cfg(test)]
pub fn with_parts(parts: Vec<crate::items::PartDef>) -> Shared {
    builtin_changed(|catalogue| catalogue.defs.extend(parts))
}

/// The built-in catalogue changed by `change` (for tests: the variations of the one car).
#[cfg(test)]
pub fn builtin_changed(change: impl FnOnce(&mut Catalogue)) -> Shared {
    changed(&builtin(), change)
}

/// `catalogue` changed by `change` (for tests).
#[cfg(test)]
pub fn changed(catalogue: &Shared, change: impl FnOnce(&mut Catalogue)) -> Shared {
    let mut catalogue = Catalogue::clone(catalogue);
    change(&mut catalogue);
    catalogue.rehash();
    Arc::new(catalogue)
}

impl Catalogue {
    /// What `wheel`'s rim, and its tire, weigh (kg): as their files say, else by their sizes.
    pub fn wheel_masses(&self, wheel: &crate::wheels::Wheel) -> [f32; 2] {
        use crate::items::{Does, Size};
        let stated = |does: Does, size: Size| {
            let def = self.defs.iter().find(|def| def.does == does)?;
            Some(def.mass_of(def.variant_of(size)?))
        };
        let material = self.designs[wheel.design].material;
        [
            stated(Does::Rim(wheel.design), Size::Rim(wheel.rim))
                .unwrap_or_else(|| wheel.rim.mass(material)),
            stated(Does::Tire(wheel.compound), Size::Tire(wheel.tire))
                .unwrap_or_else(|| wheel.tire.mass()),
        ]
    }

    /// The indices of `wheel`'s tire in its size, if it's made in it.
    pub fn rating(&self, wheel: &crate::wheels::Wheel) -> Option<crate::wheels::Rating> {
        use crate::items::{Does, Size};
        let does = Does::Tire(wheel.compound);
        let def = self.defs.iter().find(|def| def.does == does)?;
        def.variants[def.variant_of(Size::Tire(wheel.tire))?].rating
    }

    /// How `wheel`'s tire rolls carrying `load` (kg, standing).
    pub fn tire_params(
        &self,
        wheel: &crate::wheels::Wheel,
        load: f32,
    ) -> crate::physics::tire::TireParams {
        let made = &self.compounds[wheel.compound];
        let built = wheel.tire.built(&made.rubber, made.construction);
        crate::physics::tire::TireParams {
            limit: (self.rating(wheel)).map_or(built.limit, |rating| rating.limit(load)),
            ..built
        }
    }

    /// The mass of a rim with its tire (kg).
    pub fn wheel_mass(&self, wheel: &crate::wheels::Wheel) -> f32 {
        let [rim, tire] = self.wheel_masses(wheel);
        rim + tire
    }

    /// Moment of inertia of a rim with its tire (kg·m²).
    pub fn wheel_inertia(&self, wheel: &crate::wheels::Wheel) -> f32 {
        let [rim, tire] = self.wheel_masses(wheel);
        wheel.rim.inertia(rim) + wheel.tire.inertia() * (tire / wheel.tire.mass())
    }

    /// E.g. `205/55 R16 street on 16×7.0"`.
    pub fn wheel_label(&self, wheel: &crate::wheels::Wheel) -> String {
        format!(
            "{} {} on {}",
            wheel.tire.label(),
            self.compounds[wheel.compound].name.to_lowercase(),
            wheel.rim.label()
        )
    }
}

/// The catalogue the world's cars are built from: the server's.
#[derive(bevy::prelude::Resource, Clone, Debug, PartialEq)]
pub struct Current(pub Shared);

impl std::ops::Deref for Current {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.0
    }
}
