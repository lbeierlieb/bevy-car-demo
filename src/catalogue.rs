//! What cars and parts there are: chassis, gearboxes, clutches, suspension kits, paints,
//! tire compounds, engine families with their factory versions, and the engine parts by
//! slot. The server decides it and tells every player on joining; the game's code knows
//! no car by itself, only how to build and simulate whatever a catalogue describes.
//!
//! A car refers to its catalogue (`CarBuild::catalogue`, `Parts::catalogue`) and to the
//! entries in it by their place, which is also how they go over the network: both ends
//! have the same catalogue.
//!
//! The catalogue made with the game is `builtin`: the server's, unless it's given another
//! (see `chassis`, `engines` and `parts` for its entries). It isn't in the web build: a
//! browser only ever joins a server, so it has no use for it, and leaving it out shows
//! that the game's code needs no catalogue of its own.

use std::sync::Arc;

use crate::chassis::{Chassis, Gearbox};
use crate::physics::engine::families::Family;
use crate::physics::engine::parts::Slot;
use crate::physics::tire::Compound;

#[cfg(any(test, not(target_arch = "wasm32")))]
mod chassis;
#[cfg(any(test, not(target_arch = "wasm32")))]
mod engines;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod items;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod models;
/// None on the web, which has no built-in catalogue (its server serves no models).
#[cfg(all(not(test), target_arch = "wasm32"))]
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
#[cfg(any(test, not(target_arch = "wasm32")))]
mod parts;
mod wire;

#[cfg(any(test, not(target_arch = "wasm32")))]
pub use chassis::DEFAULT_CHASSIS;
/// The built-in catalogue's engine slots for the intercooler, the radiator and the diverter
/// valve (in the car; saved cars and `Parts::is_factory` need them on the web too).
pub const INTERCOOLER: usize = 12;
pub const RADIATOR: usize = 16;
/// The built-in catalogue's slots for the exhaust after the manifold (the catalyst, the
/// silencer and the pipe): the car's, like the radiator, so they don't make its engine
/// a modified one (`Parts::is_factory`).
pub const EXHAUST: [usize; 3] = [13, 14, 15];
pub const DIVERTER: usize = 20;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub use parts::{
    BLOWER_MANIFOLD, CONNECTING_RODS, CRANKSHAFT, FORGED_PISTONS, FORGED_RODS, HEAD_GASKET,
    INJECTORS, KNOCK_SENSOR, LARGE_INTERCOOLER, NO_DIVERTER, NO_INTERCOOLER, PISTONS, ROOTS_BLOWER,
    SUPERCHARGER, TURBO, injectors_part,
};

/// The built-in catalogue's slots for turbos (on the exhaust manifold's mounts) and for a
/// supercharger, and its superchargers (found by these names: `car.rs`'s masses, the
/// engine's missing parts' words, `catalogue/items.rs`'s sizes and ids).
pub const TURBO_SLOT: &str = "Turbo";
pub const SUPERCHARGER_SLOT: &str = "Supercharger";
pub const ROOTS: &str = "Roots blower";
pub const CENTRIFUGAL: &str = "Centrifugal supercharger";

/// A catalogue shared by the cars built from it.
pub type Shared = Arc<Catalogue>;

#[derive(Clone)]
pub struct Catalogue {
    pub chassis: Vec<Chassis>,
    pub gearboxes: Vec<Gearbox>,
    pub clutches: Vec<Clutch>,
    pub suspensions: Vec<Suspension>,
    /// The paint shops' (`Paint::shop`) and the dull ones cars leave the factory in.
    pub paints: Vec<Paint>,
    pub compounds: Vec<TireCompound>,
    pub families: Vec<Family>,
    /// The kinds of engine part, each with the parts there are of it (the first stock).
    pub slots: Vec<Slot>,
    /// The chassis a player starts in (with its base engine).
    pub start: usize,
    /// Every part there is (see `items`), and the stock cars built of them.
    /// The ECUs there are (each version's factory one its preset's).
    pub ecus: Vec<EcuDef>,
    /// The adapter plates there are, each bolting gearboxes of one bellhousing pattern to
    /// engines of another (see `bolting`).
    pub adapters: Vec<AdapterDef>,
    pub defs: Vec<crate::items::PartDef>,
    pub trims: Vec<crate::items::Trim>,
    /// Parts sold as one, put together as the factory does (the factory engines).
    pub assemblies: Vec<crate::items::Assembly>,
    /// Tells catalogues apart: two with the same fingerprint are the same.
    fingerprint: u64,
}

/// A clutch: how much more torque than the gearbox's stock one it passes.
/// An ECU: its hardware (`EcuModel`) and, if its maps are locked, the tune it runs (the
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

/// An adapter plate: it bolts a gearbox of the bellhousing pattern `gearbox` to an engine
/// of the pattern `engine` (`Gearbox::bellhousing`, `Family::bellhousing`). It sits on the
/// gearbox's face and stays with it when the engine is swapped.
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterDef {
    /// Stable, for saved cars and items: e.g. `adapter-plate.k-to-r`.
    pub id: String,
    pub name: String,
    pub gearbox: String,
    pub engine: String,
    pub mass: f32,
}

/// How a gearbox bolts to an engine (`Catalogue::bolting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bolting {
    /// Straight on: they have the same bellhousing pattern.
    Direct,
    /// Through this adapter plate (in `adapters`).
    Adapter(usize),
    /// Not at all.
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clutch {
    pub name: String,
    pub torque: f32,
}

/// A suspension kit: the ride frequency and damping relative to the chassis' own, the
/// extra negative camber it's aligned to, and how far either side of that the camber can
/// be set (degrees); its dampers' valving (`suspension::Valving`): rebound's rate over
/// bump's, the knee's shaft speed (m/s) and the share of the rate past it, and whether
/// they're adjustable in clicks (`CarBuild::dampers`); and their bump rubber's length.
#[derive(Clone, Debug, PartialEq)]
pub struct Suspension {
    pub name: String,
    pub ride: f32,
    pub damping: f32,
    pub camber: f32,
    pub reach: f32,
    pub rebound: f32,
    pub knee: f32,
    pub past_knee: f32,
    pub adjustable: bool,
    /// Its dampers' bump rubber's length (m of wheel travel before the hard stop, see
    /// `suspension::bump_stop`).
    pub bumper: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub name: String,
    /// sRGB.
    pub color: [f32; 3],
    /// Paint shops have it (else it's one cars leave the factory in).
    pub shop: bool,
}

/// A tire compound as it's offered, and its rubber.
#[derive(Clone, Debug, PartialEq)]
pub struct TireCompound {
    pub name: String,
    pub about: String,
    pub rubber: Compound,
}

impl Catalogue {
    /// A catalogue of these entries.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        chassis: Vec<Chassis>,
        gearboxes: Vec<Gearbox>,
        clutches: Vec<Clutch>,
        suspensions: Vec<Suspension>,
        paints: Vec<Paint>,
        compounds: Vec<TireCompound>,
        families: Vec<Family>,
        slots: Vec<Slot>,
        start: usize,
    ) -> Self {
        let mut catalogue = Self {
            chassis,
            gearboxes,
            clutches,
            suspensions,
            paints,
            compounds,
            families,
            slots,
            start,
            ecus: Vec::new(),
            adapters: Vec::new(),
            defs: Vec::new(),
            trims: Vec::new(),
            assemblies: Vec::new(),
            fingerprint: 0,
        };
        catalogue.rehash();
        catalogue
    }

    /// Works the fingerprint out again, after a change.
    pub fn rehash(&mut self) {
        self.fingerprint = self.hash();
    }

    /// FNV-1a over everything in it.
    fn hash(&self) -> u64 {
        let text = format!(
            "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}{}{:?}{:?}{:?}{:?}{:?}",
            self.chassis,
            self.gearboxes,
            self.clutches,
            self.suspensions,
            self.paints,
            self.compounds,
            self.families,
            self.slots,
            self.start,
            self.ecus,
            self.adapters,
            self.defs,
            self.trims,
            self.assemblies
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

    /// How `gearbox` bolts to an engine of `family`: straight on if their bellhousings
    /// have the same pattern; else through an adapter plate made for the two patterns, but
    /// never a transverse gearbox (it would turn the wrong way on an engine of another
    /// family: the B series turns the other way round from the K series).
    pub fn bolting(&self, gearbox: usize, family: usize) -> Bolting {
        let (gearbox, family) = (&self.gearboxes[gearbox], &self.families[family]);
        if gearbox.bellhousing == family.bellhousing {
            return Bolting::Direct;
        }
        if gearbox.kind == crate::chassis::GearboxKind::Transverse {
            return Bolting::Never;
        }
        (self.adapters.iter())
            .position(|a| a.gearbox == gearbox.bellhousing && a.engine == family.bellhousing)
            .map_or(Bolting::Never, Bolting::Adapter)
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

/// The catalogue made with the game.
#[cfg(any(test, not(target_arch = "wasm32")))]
pub fn builtin() -> Shared {
    use std::sync::LazyLock;
    static BUILTIN: LazyLock<Shared> = LazyLock::new(|| {
        let cars = chassis::cars();
        Arc::new(items::with_items(builtin_parts(&cars), &cars))
    });
    BUILTIN.clone()
}

/// The built-in catalogue before its items: its engines' presets fitting their factory
/// ECUs.
#[cfg(any(test, not(target_arch = "wasm32")))]
fn builtin_parts(cars: &[chassis::Car]) -> Catalogue {
    let mut catalogue = Catalogue::new(
        cars.iter().map(|car| car.chassis.clone()).collect(),
        chassis::gearboxes(),
        chassis::clutches(),
        chassis::suspensions(),
        chassis::paints(),
        parts::compounds(),
        engines::families(),
        parts::slots(),
        DEFAULT_CHASSIS,
    );
    catalogue.ecus = engines::ecus(&mut catalogue);
    catalogue.adapters = chassis::adapters();
    catalogue.rehash();
    catalogue
}

/// The built-in catalogue changed by `change` (for tests: the variations of the one car).
#[cfg(test)]
pub fn builtin_changed(change: impl FnOnce(&mut Catalogue)) -> Shared {
    let mut catalogue = Catalogue::clone(&builtin());
    change(&mut catalogue);
    catalogue.rehash();
    Arc::new(catalogue)
}

impl Catalogue {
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
