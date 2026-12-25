//! The catalogue's part definitions and trims: the products of its files (`files`), and what
//! holds a rim and a tire together.

use std::sync::Arc;

use crate::cluster::{Cluster, Look};

use super::chassis::shells;
use super::engines::each_engine_part;
use super::files::{self, Contents, EnginePart, Product, Slots, Sort};
use super::panels::Made as Laid;
pub use super::parts::INTAKE_MANIFOLD;
use super::parts::{
    BOOST_CONTROL, CAM_PHASERS, CAMSHAFTS, CONNECTING_RODS, CRANKSHAFT, DIRECT_INJECTORS,
    EGT_PROBE, FLEX_SENSOR, FLYWHEEL, HEAD_GASKET, HIGH_PRESSURE_PUMP, INJECTORS, KNOCK_SENSOR,
    LAMBDA_SENSOR, MAP_SENSOR, PISTONS, PORTING, SUPERCHARGER, THROTTLE_BODY, VALVE_SPRINGS,
    rough_size,
};
use super::roles::{Role, on_shell};
use super::{Catalogue, DIVERTER, INTERCOOLER, RADIATOR, Shared};
use crate::body::addons::{Addon, Sheet};
use crate::chassis::{GearboxKind, Tunnel};
use crate::items::{
    Aero, Assembly, Craft, Does, Hub, Kind, Knob, OVERHEAD_CAMS, PartDef, Size, SlotDef, Steers,
    TUNNEL, Variant, Wear, carburettor_knobs, damper_knobs, engine_knobs, knuckle_knobs,
    tire_knobs, top_mount_knobs, valve_knobs, wing_knobs,
};
use crate::physics::engine::families::Family;
use crate::physics::engine::hardware::CamDrive;
use crate::physics::engine::parts::{Change, Effect, Field, Part};
use crate::physics::exhaust::Stage;
use crate::physics::shafts::AxleDrive;
use crate::wheels::{Rim, TireSize};

/// What's in a cylinder head: the work on its ports, the camshafts, the springs, the phasers.
pub const HEAD_SLOTS: [usize; 4] = [PORTING, CAMSHAFTS, VALVE_SPRINGS, CAM_PHASERS];

/// `catalogue` with its part definitions (those of the products in `contents`), the stock cars
/// and the engines sold whole. `all`: with the parts made for tests besides (`tuning`), and
/// tires in every size, for tests of what the physics does with hardware the factory doesn't
/// fit (`catalogue::with_every_variant`).
pub(super) fn with_items(
    catalogue: Catalogue,
    contents: &Contents,
    all: bool,
) -> Result<Catalogue, String> {
    let mut catalogue = catalogue;
    catalogue.defs = defs(&catalogue, contents, &super::panels::all(contents)?, all);
    // A product with the id of a part from the code (the wheel, a "None").
    for (id, file) in contents.ids() {
        if catalogue.defs.iter().filter(|def| def.id == id).count() > 1 {
            return Err(format!("{file}: there's another part {id}"));
        }
    }
    for def in &catalogue.defs {
        for id in def.slots.iter().filter_map(|slot| slot.stock.as_ref()) {
            if !catalogue.defs.iter().any(|def| def.id == *id) {
                let file = contents.file(&def.id);
                return Err(format!("{file}: there's no {id}, which goes into it"));
            }
        }
    }
    let shared: Shared = Arc::new(catalogue.clone());
    catalogue.trims = super::trims::all(&shared, contents)?;
    catalogue.assemblies = engines(&catalogue);
    Ok(catalogue)
}

/// The place of the part `id`.
pub(super) fn find_part(catalogue: &Catalogue, id: &str) -> Option<usize> {
    catalogue.defs.iter().position(|def| def.id == id)
}

/// The part a product's file makes: of `kind`, doing `does`, the rest as its envelope says.
fn made<K: Sort>(catalogue: &Catalogue, product: &Product<K>, kind: Kind, does: Does) -> Def {
    // (What a size weighs by its kind's rule, where nothing's said.)
    let weighs = |variant: &files::Variant<K::Size>| match (variant.mass, product.mass) {
        (None, None) => product.data.weighs(&variant.size),
        (own, _) => own,
    };
    let variants: Vec<Variant> = (product.variants.iter())
        .map(|variant| Variant {
            name: variant.name.clone().unwrap_or_default(),
            size: K::size(&variant.size),
            mass: weighs(variant),
            price: variant.price,
            rating: K::rating(&variant.size),
        })
        .collect();
    let mass = (product.mass)
        .or_else(|| variants.first().and_then(|variant| variant.mass))
        .unwrap_or(0.0);
    Def {
        maker: (catalogue.makers.iter()).position(|maker| maker.id == product.maker),
        mounts: product.interfaces.clone(),
        price: product.price,
        variants,
        ..Def::new(&product.id, &product.name, kind, does, product.packed, mass)
    }
}

/// `def` in every one of `sizes` (with what each weighs) besides its own, for tests.
fn in_every_size(def: Def, sizes: impl Iterator<Item = (Size, f32)>) -> Def {
    let mut def = def;
    for (size, mass) in sizes {
        if def.variants.iter().all(|variant| variant.size != size) {
            def.variants.push(Variant {
                name: size.label(),
                size,
                mass: Some(mass),
                price: None,
                rating: None,
            });
        }
    }
    def
}

/// The part a tire's file makes: its rubber is the catalogue's compound `c`.
fn tire(catalogue: &Catalogue, c: usize, product: &Product<files::Tire>, all: bool) -> Def {
    let def = made(catalogue, product, Kind::Tire, Does::Tire(c))
        .wears(Wear::Tread)
        .wears(Wear::Cords)
        .knobs(tire_knobs());
    let weight = product.data.construction.weight;
    let sizes = TireSize::all().map(|size| (Size::Tire(size), size.mass() * weight));
    if all { in_every_size(def, sizes) } else { def }
}

/// The part a rim's file makes, the catalogue's design `d`; `all`: the tests' own plain ones in
/// every size.
fn rim(catalogue: &Catalogue, d: usize, product: &Product<files::Rim>, all: bool) -> Def {
    let def = made(catalogue, product, Kind::Rim, Does::Rim(d));
    let material = product.data.material;
    let sizes = Rim::all().map(|size| (Size::Rim(size), size.mass(material)));
    if all && product.id.starts_with("rim.") {
        in_every_size(def, sizes)
    } else {
        def
    }
}

/// A corner's uprights with places for a hub and the brake's caliper, and the hubs with one for a
/// wheel and one for a brake disc of their bolt pattern.
fn hubs(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for product in &contents.knuckles {
        let does = Does::Knuckle(product.data.steering.map(|made| Steers {
            lock: made.lock,
            ackermann: made.ackermann,
        }));
        let hub = on(slot("Hub", Kind::Hub, true), &product.data.hub);
        let caliper = on(
            slot("Brake caliper", Kind::Caliper, true),
            &product.data.caliper,
        );
        let def = made(catalogue, product, Kind::Knuckle, does);
        add(def.slots(vec![hub, caliper]).knobs(knuckle_knobs()));
    }
    for product in &contents.hubs {
        let files::Hub {
            bolts, bore, face, ..
        } = product.data;
        let does = Does::Hub(Hub {
            bolts,
            bore: (bore * 10.0).round() as u16,
            face: face / 1000.0,
        });
        let wheel = slot("Wheel", Kind::Wheel, true);
        let disc = slot("Brake disc", Kind::Disc, true);
        let slots = [wheel, disc].map(|slot| on(slot, &bolts.interface()));
        add(made(catalogue, product, Kind::Hub, does).slots(slots.into()));
    }
}

/// The simple universal parts' (seats, horns, bushings, plates, gadgets, instrument clusters):
/// each a product in one form.
fn simple(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for product in &contents.seats {
        let kind = Kind::Seat(product.data.place);
        let chair = product.data.chair;
        let slots = own_slots(&product.data.slots);
        // (On a bracket it's the seat that's moved.)
        let knobs = chair
            .filter(|_| slots.is_empty())
            .map(|chair| chair.knobs());
        let does = chair.map_or(Does::Nothing, Does::Seat);
        add(made(catalogue, product, kind, does)
            .knobs(knobs.unwrap_or_default())
            .slots(slots));
    }
    for product in &contents.horns {
        let does = Does::Horn(product.data.sound);
        add(made(catalogue, product, Kind::Horn, does));
    }
    for product in &contents.bushings {
        let does = Does::Bushings(product.data.give);
        add(made(catalogue, product, Kind::Bushings, does));
    }
    for product in &contents.top_mounts {
        let plates = product.data.plates;
        let def = made(catalogue, product, Kind::TopMounts, Does::TopMounts(plates));
        add(def.knobs(top_mount_knobs(plates)));
    }
    for product in &contents.gadgets {
        let kind = Kind::Gadget(product.data.does);
        add(made(catalogue, product, kind, Does::Nothing));
    }
    for product in &contents.clusters {
        let files::Cluster {
            speedo, revs, red, ..
        } = product.data;
        let cluster = Cluster {
            speedo,
            revs,
            red,
            look: Look::Dials(contents.dials[&product.data.dials].clone()),
        };
        add(made(
            catalogue,
            product,
            Kind::Cluster,
            Does::Cluster(cluster),
        ));
    }
}

/// The brakes: calipers with a place for their pads, discs, pads, and what presses them.
fn brakes(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for product in &contents.calipers {
        let does = Does::Caliper(product.data.figures());
        let pads = on(slot("Brake pads", Kind::Pads, true), &product.data.pads);
        add(made(catalogue, product, Kind::Caliper, does).slots(vec![pads]));
    }
    for product in &contents.discs {
        let does = Does::Disc(product.data);
        add(made(catalogue, product, Kind::Disc, does).on(&product.data.bolts.interface()));
    }
    for product in &contents.pads {
        let does = Does::Pads(product.data);
        add(made(catalogue, product, Kind::Pads, does).wears(Wear::Pads));
    }
    for product in &contents.master_cylinders {
        let does = Does::MasterCylinder(product.data);
        add(made(catalogue, product, Kind::MasterCylinder, does));
    }
    for product in &contents.boosters {
        let does = Does::Booster(product.data.figures());
        add(made(catalogue, product, Kind::Booster, does));
    }
    for product in &contents.brake_valves {
        let def = made(catalogue, product, Kind::BrakeValve, Does::BrakeValve);
        add(def.knobs(valve_knobs()));
    }
    for product in &contents.brake_ducts {
        let does = Does::BrakeDucts(product.data.air);
        add(made(catalogue, product, Kind::BrakeDucts, does));
    }
    for product in &contents.fuel_tanks {
        let pump = on(slot("Fuel pump", Kind::FuelPump, true), FUEL_PUMP);
        let def = made(
            catalogue,
            product,
            Kind::FuelTank,
            Does::FuelTank(product.data),
        );
        add(def.slots(vec![pump]));
    }
    for product in &contents.fuel_pumps {
        let does = Does::FuelPump(product.data);
        add(made(catalogue, product, Kind::FuelPump, does).on(FUEL_PUMP));
    }
}

/// The parts at the corners and between them, made for a chassis: springs, dampers,
/// anti-roll bars (for tests, `all`: those in more sizes than the factory's).
fn corners(catalogue: &Catalogue, contents: &Contents, all: bool, add: &mut impl FnMut(Def)) {
    for product in &contents.springs {
        let does = Does::Spring {
            made: product.data,
            coilover: product.interfaces.is_empty(),
        };
        add(made(catalogue, product, Kind::Spring, does));
    }
    for product in &contents.dampers {
        let does = Does::Damper(product.data);
        let def = made(catalogue, product, Kind::Damper, does);
        add(def.knobs(damper_knobs(&product.data)));
    }
    for product in &contents.bars {
        let does = Does::AntiRollBar {
            axle: product.data.axle as usize,
            rate: product.data.rate,
            run: product.data.run,
        };
        let def = made(catalogue, product, Kind::AntiRollBar, does);
        let mass = def.mass;
        let sizes = (10..=32).map(|mm| (Size::Bar(mm), mass));
        add(if all { in_every_size(def, sizes) } else { def });
    }
}

/// `slot` for what goes into `place` of a housing.
fn inside_of(slot: SlotDef, place: &files::Inside) -> SlotDef {
    stocked(on(slot, &place.goes), &place.stock)
}

/// The drive's parts: gearboxes and axle drives with what goes into them, clutches, and the shafts
/// made for a chassis. The gearboxes' and clutches' places are the catalogue's (`load::hardware`
/// makes the lists of the same products).
fn driveline(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for (g, product) in contents.gearboxes.iter().enumerate() {
        let data = &product.data;
        // Its differential, unless it's inline (then it's in the axle drive), and a centre
        // coupling with a transfer output.
        let differential = (data.differential.iter())
            .map(|place| inside_of(slot("Differential", Kind::Differential, true), place));
        let centre = (data.centre.iter())
            .map(|place| inside_of(slot("Centre coupling", Kind::Centre, false), place));
        let slots = differential.chain(centre).collect();
        // A transverse gearbox on its engine's bellhousing (it stays with its engine
        // family: they don't all turn the same way), the others on the shell.
        let def = made(catalogue, product, Kind::Gearbox, Does::Gearbox(g))
            .on(&data.mount())
            .wears(Wear::Gears)
            .slots(slots);
        add(def);
    }
    for product in &contents.axle_drives {
        let data = &product.data;
        let does = Does::AxleDrive(AxleDrive {
            prop_shaft: data.prop_shaft.clone(),
            drive_shafts: data.drive_shafts.clone(),
            case: data.case,
        });
        let differential = slot("Differential", Kind::Differential, true);
        add(made(catalogue, product, Kind::AxleDrive, does)
            .slots(vec![inside_of(differential, &data.differential)]));
    }
    for product in &contents.differentials {
        let does = Does::Differential(product.data.slip);
        add(made(catalogue, product, Kind::Differential, does));
    }
    for product in &contents.centres {
        let files::Centre { front, coupling } = product.data;
        let does = Does::Centre { front, coupling };
        add(made(catalogue, product, Kind::Centre, does));
    }
    for (k, product) in contents.clutches.iter().enumerate() {
        add(made(catalogue, product, Kind::Clutch, Does::Clutch(k)).wears(Wear::Clutch));
    }
    for product in &contents.drive_shafts {
        let does = Does::DriveShafts(product.data.clone());
        add(made(catalogue, product, Kind::DriveShafts, does)
            .on(&product.data.hub)
            .wears(Wear::Shaft));
    }
    for product in &contents.prop_shafts {
        let does = Does::PropShaft(product.data.clone());
        add(made(catalogue, product, Kind::PropShaft, does)
            .on(&product.data.axle)
            .needs(TUNNEL)
            .wears(Wear::Shaft));
    }
}

/// The exhaust's parts after the engine and the intake's before it, each made for a chassis.
fn exhausts(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for product in &contents.exhausts {
        let does = Does::Piping(product.data.part());
        add(made(
            catalogue,
            product,
            Kind::Piping(product.data.place),
            does,
        ));
    }
    for product in &contents.intakes {
        let does = Does::Piping(product.data.part());
        let def = made(catalogue, product, Kind::Piping(product.data.place), does);
        add(match product.data.place.charged() {
            true => def.wears(Wear::Coupler),
            false => def,
        });
    }
}

/// What's made to a shape of its own (`Item::shape`), one a kind: a pipe for each place of the exhaust,
/// a header for each engine family. After all that's sold, so nothing takes one for a stock part.
fn made_parts(catalogue: &Catalogue, add: &mut impl FnMut(Def)) {
    for stage in Stage::ALL {
        let name = match stage {
            Stage::Catalyst => "Pipe for the catalyst's place",
            Stage::Silencer => "Pipe for the silencer's place",
            Stage::Front => "Made front pipe",
            Stage::Middle => "Made middle pipe",
            Stage::Tail => "Made tailpipe",
            // (Nobody bends a filter.)
            Stage::Filter => continue,
            Stage::Inlet => "Made inlet pipe",
            Stage::Hot => "Made hot charge pipe",
            Stage::Cold => "Made cold charge pipe",
        };
        let id = format!("made.{}", stage.name().replace(' ', "-"));
        // (Its mass and its size are its shape's.)
        let kind = Kind::Piping(stage);
        let def = Def::new(&id, name, kind, Does::MadePipe, [1.0, 0.2, 0.2], 0.0);
        add(match stage.charged() {
            true => def.wears(Wear::Coupler),
            false => def,
        });
    }
    for (f, family) in catalogue.families.iter().enumerate() {
        let id = format!("made.header.{}", family.id);
        let sensors = [LAMBDA_SENSOR, EGT_PROBE].map(|slot| in_engine(catalogue, slot));
        let does = Does::MadeHeader { family: f };
        let cylinders = family.versions.first().map_or(0, |v| v.block.cylinders);
        add(Def::new(
            &id,
            "Made header",
            Kind::Manifold,
            does,
            [0.6, 0.4, 0.3],
            0.0,
        )
        .on(&exhaust_mount(&family.id))
        .for_cylinders(cylinders as usize)
        .slots(sensors.into()));
    }
}

pub(super) struct Def {
    id: String,
    maker: Option<usize>,
    price: u32,
    variants: Vec<Variant>,
    name: String,
    kind: Kind,
    does: Does,
    mounts: Vec<String>,
    size: [f32; 3],
    mass: f32,
    painted: bool,
    absent: bool,
    wear: Vec<Wear>,
    cylinders: u8,
    bores: bool,
    needs: Vec<String>,
    provides: Vec<String>,
    knobs: Vec<Knob>,
    slots: Vec<SlotDef>,
    sheet: Option<Sheet>,
    addon: Option<Box<Addon>>,
    sport: bool,
}

impl Def {
    pub(super) fn new(
        id: &str,
        name: &str,
        kind: Kind,
        does: Does,
        size: [f32; 3],
        mass: f32,
    ) -> Self {
        Self {
            id: id.into(),
            maker: None,
            price: 0,
            variants: Vec::new(),
            name: name.into(),
            kind,
            does,
            mounts: Vec::new(),
            size,
            mass,
            painted: false,
            absent: false,
            wear: Vec::new(),
            cylinders: 0,
            bores: false,
            needs: Vec::new(),
            provides: Vec::new(),
            knobs: Vec::new(),
            slots: Vec::new(),
            sheet: None,
            addon: None,
            sport: false,
        }
    }

    /// A panel of `sheet`, drawn by `addon` where its body's model has no piece for it, or as the
    /// model's `sport` make of it.
    pub(super) fn panel(mut self, sheet: Sheet, addon: Option<Addon>, sport: bool) -> Self {
        self.sport = sport;
        self.sheet = Some(sheet);
        self.addon = addon.map(Box::new);
        self
    }

    pub(super) fn needs(mut self, what: &str) -> Self {
        self.needs.push(what.into());
        self
    }

    pub(super) fn provides(mut self, what: &str) -> Self {
        self.provides.push(what.into());
        self
    }

    /// Goes on the mount `mount` (see `SlotDef::mount`).
    pub(super) fn on(mut self, mount: &str) -> Self {
        self.mounts.push(mount.into());
        self
    }

    pub(super) fn painted(mut self) -> Self {
        self.painted = true;
        self
    }

    pub(super) fn wears(mut self, wear: Wear) -> Self {
        self.wear.push(wear);
        self
    }

    /// Made for an engine of `cylinders` cylinders (its wear per cylinder).
    pub(super) fn for_cylinders(mut self, cylinders: usize) -> Self {
        self.cylinders = cylinders as u8;
        self
    }

    pub(super) fn bored(mut self) -> Self {
        self.bores = true;
        self
    }

    pub(super) fn knobs(mut self, knobs: Vec<Knob>) -> Self {
        self.knobs = knobs;
        self
    }

    pub(super) fn slots(mut self, slots: Vec<SlotDef>) -> Self {
        self.slots = slots;
        self
    }

    pub(super) fn done(self) -> PartDef {
        PartDef {
            id: self.id,
            maker: self.maker,
            variants: self.variants,
            name: self.name,
            kind: self.kind,
            does: self.does,
            mounts: self.mounts,
            size: self.size,
            mass: self.mass,
            price: self.price,
            painted: self.painted,
            absent: self.absent,
            wear: self.wear,
            cylinders: self.cylinders,
            bores: self.bores,
            needs: self.needs,
            provides: self.provides,
            knobs: self.knobs,
            slots: self.slots,
            sheet: self.sheet,
            sport: self.sport,
            addon: self.addon,
        }
    }
}

/// The trade a part of `kind` is the work of.
fn craft(kind: Kind) -> Craft {
    match kind {
        Kind::Chassis | Kind::Body(_) => Craft::Body,
        Kind::Tunnel | Kind::Flares => Craft::Welding,
        Kind::Seat(_) | Kind::Deadening => Craft::Interior,
        Kind::Ecu | Kind::Gadget(_) | Kind::Horn | Kind::Cluster => Craft::Electronics,
        Kind::Wheel | Kind::Rim | Kind::Tire => Craft::Wheels,
        Kind::Caliper
        | Kind::Disc
        | Kind::Pads
        | Kind::MasterCylinder
        | Kind::Booster
        | Kind::BrakeValve
        | Kind::BrakeDucts => Craft::Brakes,
        Kind::Spring
        | Kind::Damper
        | Kind::AntiRollBar
        | Kind::Bushings
        | Kind::TopMounts
        | Kind::Knuckle
        | Kind::Hub
        | Kind::FrontSubframe => Craft::Suspension,
        Kind::Gearbox
        | Kind::Clutch
        | Kind::AxleDrive
        | Kind::Differential
        | Kind::Centre
        | Kind::PropShaft
        | Kind::DriveShafts
        | Kind::RearSubframe => Craft::Drivetrain,
        Kind::LongBlock | Kind::EngineMounts => Craft::Engines,
        Kind::Head => Craft::EngineInsides,
        Kind::Piping(stage) if stage.takes_air() => Craft::BoltOns,
        Kind::Manifold | Kind::Turbo | Kind::Piping(_) => Craft::Exhaust,
        Kind::Fans => Craft::Cooling,
        Kind::FuelTank | Kind::FuelPump => Craft::BoltOns,
        Kind::EnginePart(slot) => match slot {
            CRANKSHAFT | CONNECTING_RODS | PISTONS | HEAD_GASKET | PORTING | CAMSHAFTS
            | VALVE_SPRINGS | CAM_PHASERS => Craft::EngineInsides,
            DIVERTER | LAMBDA_SENSOR | EGT_PROBE => Craft::Exhaust,
            RADIATOR | INTERCOOLER => Craft::Cooling,
            _ => Craft::BoltOns,
        },
    }
}

/// A slot taking any part of its kind.
pub(super) fn slot(name: &str, kind: Kind, required: bool) -> SlotDef {
    SlotDef {
        name: name.into(),
        kind,
        required,
        mount: None,
        craft: craft(kind),
        stock: None,
    }
}

/// `slot` offering the mount `mount` (see `SlotDef::mount`).
pub(super) fn on(slot: SlotDef, mount: &str) -> SlotDef {
    SlotDef {
        mount: Some(mount.into()),
        ..slot
    }
}

/// `slot` whose stock part is `part` (its id: see `SlotDef::stock`).
pub(super) fn stocked(slot: SlotDef, part: &str) -> SlotDef {
    SlotDef {
        stock: Some(part.into()),
        ..slot
    }
}

/// What's in any tank.
pub const FUEL_PUMP: &str = "fuel pump";
/// What's bolted to any radiator's back.
pub const RADIATOR_FANS: &str = "radiator fans";

/// The mounts of an engine family (its id): what's made for it names the one it goes on, "b-series
/// camshafts". A crankshaft goes into blocks made for its stroke (m), connecting rods onto
/// crankshafts of theirs, pistons into bores of theirs (`items::pistons_for`).
pub fn made_for(family: &str, what: &str) -> String {
    format!("{family} {what}")
}

pub fn crank_mount(family: &str, stroke: f32) -> String {
    format!("{family} crankshaft, {:.1} mm stroke", stroke * 1e3)
}

pub fn rods_mount(family: &str, stroke: f32) -> String {
    format!("{family} connecting rods, {:.1} mm stroke", stroke * 1e3)
}

/// On its blocks, for cylinder heads; on its heads, for exhaust manifolds; on engine mounts, for
/// its engines.
pub fn head_mount(family: &str) -> String {
    made_for(family, "head")
}

pub fn exhaust_mount(family: &str) -> String {
    made_for(family, "exhaust ports")
}

pub fn engine_mount(family: &str) -> String {
    made_for(family, "engine")
}

/// The mount a transverse gearbox of a bellhousing pattern goes on, on an engine of that pattern.
pub fn bellhousing_mount(pattern: &str) -> String {
    format!("{pattern} bellhousing")
}

/// The mount a gearbox of `kind` goes on (where a chassis' gearbox sits: across the car,
/// along it, at the rear axle).
pub fn gearbox_mount(kind: GearboxKind) -> String {
    format!("{} gearbox", kind.name())
}

/// The slot of `role` (the `n`th of its names) as a file has it: called and `required` as
/// usual unless `place` says otherwise.
fn placed(role: Role, name: &str, place: &files::Place) -> SlotDef {
    SlotDef {
        name: place.name.as_deref().unwrap_or(name).into(),
        mount: place.mount.clone(),
        ..slot(name, role.kind(), place.required.unwrap_or(role.required()))
    }
}

/// A shell's slots, in the order every car has them.
fn shell_slots(slots: &Slots) -> Vec<SlotDef> {
    (on_shell().into_iter())
        .filter_map(|(role, n)| Some(placed(role, role.names()[n], slots.get(role)?)))
        .collect()
}

/// The slots of a part made for a shell (a panel, a subframe): one for each of its places.
fn own_slots(slots: &Slots) -> Vec<SlotDef> {
    (slots.0.iter())
        .map(|(role, place)| placed(*role, role.single(), place))
        .collect()
}

/// The slot on engine mounts for an engine of `family` (a long block with what's on it):
fn engine_slot(family: &str) -> SlotDef {
    on(slot("Engine", Kind::LongBlock, true), &engine_mount(family))
}

/// The engine mounts made for a chassis' subframe and an engine family, for its own engines and
/// swaps between the factory engines.
fn engine_mounts(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for product in &contents.engine_mounts {
        let family = family_of(catalogue, &product.data.family);
        let does = Does::EngineMounts { family };
        add(made(catalogue, product, Kind::EngineMounts, does)
            .slots(vec![engine_slot(&product.data.family)]));
    }
}

/// The place of the engine family `id`, which `engines::families` checked is there.
fn family_of(catalogue: &Catalogue, id: &str) -> usize {
    (catalogue.families.iter())
        .position(|family| family.id == id)
        .unwrap_or_else(|| panic!("no engine family {id}"))
}

/// The shells, and the parts made for one alone: panels, flares, sound deadening, subframes,
/// floor tunnels.
fn shells_and_theirs(
    catalogue: &Catalogue,
    contents: &Contents,
    panels: &[Laid],
    add: &mut impl FnMut(Def),
) {
    for (c, shell) in shells(contents).into_iter().enumerate() {
        let def = made(catalogue, shell, Kind::Chassis, Does::Chassis(c))
            .painted()
            // (The interior mirror's.)
            .knobs(crate::adjust::mirror_knobs())
            .slots(shell_slots(&shell.data.slots));
        add(match shell.data.drive.tunnel {
            Tunnel::Factory => def.provides(TUNNEL),
            _ => def,
        });
    }
    for laid in panels {
        let product = &laid.product;
        let files::Panel {
            panel,
            made: sheet,
            figures,
            air,
            arch,
            openings,
            sport,
            ..
        } = &product.data;
        let angle = (air.as_ref().and_then(|air| air.angle))
            .or_else(|| figures.as_ref().and_then(|figures| figures.angle()));
        let does = match (arch, air) {
            (Some(wider), _) => Does::Arch { wider: *wider },
            (None, None) if laid.air.is_some() => Does::Body(laid.air.unwrap_or_default()),
            (None, air) => Does::Body(Aero {
                drag: air.as_ref().map_or(0.0, |air| air.drag),
                downforce: air.as_ref().map_or([0.0; 2], |air| air.downforce),
                ground: air.as_ref().map_or(0.0, |air| air.ground),
                wing: angle.is_some(),
                openings: *openings,
            }),
        };
        let knobs = match panel {
            crate::items::Panel::Mirror => Some(crate::adjust::mirror_knobs()),
            _ => angle.map(|angle| wing_knobs(angle.low, angle.high, angle.default)),
        };
        add(made(catalogue, product, Kind::Body(*panel), does)
            .painted()
            .knobs(knobs.unwrap_or_default())
            .slots(own_slots(&product.data.slots))
            .panel(*sheet, laid.addon.clone(), *sport));
    }
    for product in &contents.flares {
        let wider = product.data.arch;
        add(made(catalogue, product, Kind::Flares, Does::Arch { wider }).painted());
    }
    for product in &contents.deadenings {
        let does = Does::Deadening(product.data.share);
        add(made(catalogue, product, Kind::Deadening, does));
    }
    for product in &contents.front_subframes {
        let (linkage, wider) = (product.data.linkage, product.data.wider);
        let does = Does::FrontSubframe { linkage, wider };
        add(made(catalogue, product, Kind::FrontSubframe, does)
            .slots(own_slots(&product.data.slots)));
    }
    for product in &contents.rear_subframes {
        let data = &product.data;
        let does = Does::RearSubframe {
            mount: data.slots.get(Role::RearAxleDrive).is_some(),
            linkage: data.linkage,
            wider: data.wider,
        };
        add(made(catalogue, product, Kind::RearSubframe, does).slots(own_slots(&data.slots)));
    }
    for product in &contents.tunnels {
        add(made(catalogue, product, Kind::Tunnel, Does::Tunnel).provides(TUNNEL));
    }
}

/// A slot for the catalogue's engine slot `s`. Whatever's made for a family
/// (its id) goes on its mount there (`mounted`).
pub(super) fn in_engine(catalogue: &Catalogue, s: usize) -> SlotDef {
    slot(&catalogue.slots[s].name, Kind::EnginePart(s), true)
}

fn mounted(slot: SlotDef, family: &str) -> SlotDef {
    let mount = made_for(family, &slot.name.to_lowercase());
    on(slot, &mount)
}

/// The part an engine part's file makes: what every kind has.
fn engine_part<K: EnginePart>(catalogue: &Catalogue, product: &Product<K>) -> Def {
    let slot = &catalogue.slots[K::SLOT];
    let part = (slot.parts.iter())
        .position(|part| part.id == product.id)
        .unwrap_or_else(|| panic!("the slots lack {}", product.id));
    // (A turbo goes on a manifold's mount, not into a slot of the engine's.)
    let kind = if slot.mounted {
        Kind::Turbo
    } else {
        Kind::EnginePart(K::SLOT)
    };
    let does = Does::EnginePart {
        slot: K::SLOT,
        part,
    };
    let mut def = made(catalogue, product, kind, does);
    def.mounts.extend(product.data.mount());
    // Phasers and switching cams turn or rock cams in the head.
    if moves_overhead_cams(&slot.parts[part]) {
        def.needs.push(OVERHEAD_CAMS.into());
    }
    def
}

/// The engines, and where each part goes: in the long block the crankshaft, with the connecting
/// rods on it and the pistons on them, the head gasket and the head; in the head the ports' work,
/// cams, springs and phasers; bolted onto the block the flywheel, with the clutch on it, a
/// supercharger and the knock sensor; onto the head the intake manifold, with the throttle body and
/// (if it has bosses for them) the injectors on it, the exhaust manifold, with its turbos and
/// sensors, and direct injectors with their pump (if it has bores for them). The car has the rest: the exhaust from the catalyst back, cooling, the
/// intercooler, the diverter valve, the ECU.
fn engine_parts(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    let in_engine = |s: usize| in_engine(catalogue, s);
    let cylinders = |family: &str| {
        let family = &catalogue.families[family_of(catalogue, family)];
        family.layout.cylinders() as usize
    };
    for product in &contents.blocks {
        let family = &product.data.family;
        let f = family_of(catalogue, family);
        let made_of = &catalogue.families[f];
        let v = (made_of.versions.iter())
            .position(|version| version.code == product.data.code)
            .unwrap_or_else(|| panic!("no version {}", product.data.code));
        let version = &made_of.versions[v];
        // The block with its insides (the crankshaft, for its stroke, with the rods on it and the
        // pistons on them; the head gasket), the head on it, which carries the rest, the
        // flywheel and a supercharger beside it.
        let mut slots = vec![
            on(
                in_engine(CRANKSHAFT),
                &crank_mount(family, version.block.stroke),
            ),
            mounted(in_engine(HEAD_GASKET), family),
        ];
        slots.push(on(
            slot("Cylinder head", Kind::Head, true),
            &head_mount(family),
        ));
        slots.push(mounted(in_engine(FLYWHEEL), family));
        slots.push(in_engine(SUPERCHARGER));
        // A transverse gearbox of its bellhousing's pattern on it (not engine shop work).
        slots.push(on(
            slot("Gearbox", Kind::Gearbox, false),
            &bellhousing_mount(&made_of.bellhousing),
        ));
        slots.push(in_engine(KNOCK_SENSOR));
        slots.push(in_engine(MAP_SENSOR));
        slots.push(in_engine(BOOST_CONTROL));
        slots.push(in_engine(FLEX_SENSOR));
        let does = Does::Block {
            family: f,
            version: v,
        };
        let mut def = made(catalogue, product, Kind::LongBlock, does)
            .bored()
            .knobs(engine_knobs())
            .on(&engine_mount(family))
            .slots(slots);
        // (The file has the engine's name.)
        def.name = format!("{} {} long block", version.code, version.name);
        add(def);
    }
    for product in &contents.heads {
        let family = &product.data.family;
        let f = family_of(catalogue, family);
        let h = (catalogue.families[f].heads.iter())
            .position(|head| head.id == product.id)
            .unwrap_or_else(|| panic!("no head {}", product.id));
        // Its valvetrain inside, the intake and exhaust manifolds on its ports.
        debug_assert_eq!(HEAD_SLOTS, [PORTING, CAMSHAFTS, VALVE_SPRINGS, CAM_PHASERS]);
        let mut slots = vec![
            in_engine(PORTING),
            mounted(in_engine(CAMSHAFTS), family),
            mounted(in_engine(VALVE_SPRINGS), family),
            mounted(in_engine(CAM_PHASERS), family),
            mounted(in_engine(INTAKE_MANIFOLD), family),
            on(
                slot("Exhaust manifold", Kind::Manifold, true),
                &exhaust_mount(family),
            ),
        ];
        if product.data.direct {
            slots.extend(
                [DIRECT_INJECTORS, HIGH_PRESSURE_PUMP].map(|s| mounted(in_engine(s), family)),
            );
        }
        let does = Does::Head { family: f, head: h };
        let def = made(catalogue, product, Kind::Head, does)
            .on(&head_mount(family))
            .wears(Wear::Valves)
            .for_cylinders(cylinders(family))
            .slots(slots);
        add(match product.data.valves.cams {
            CamDrive::Ohv => def,
            _ => def.provides(OVERHEAD_CAMS),
        });
    }
    for product in &contents.exhaust_manifolds {
        let f = family_of(catalogue, &product.data.family);
        let family = &catalogue.families[f];
        let m = (family.manifolds.iter())
            .position(|manifold| manifold.id == product.id)
            .unwrap_or_else(|| panic!("no manifold {}", product.id));
        let does = Does::Manifold {
            family: f,
            manifold: m,
        };
        add(made(catalogue, product, Kind::Manifold, does)
            .on(&exhaust_mount(&family.id))
            .slots(manifold_slots(catalogue, family, m)));
    }
    // What carries other parts, or wears.
    for product in &contents.crankshafts {
        let made = &product.data;
        let rods = rods_mount(&made.family, files::stroke(made.stroke));
        add(engine_part(catalogue, product)
            .wears(Wear::Bearings)
            .for_cylinders(cylinders(&made.family))
            .slots(vec![on(in_engine(CONNECTING_RODS), &rods)]));
    }
    for product in &contents.connecting_rods {
        // (Any pistons go on: whether they suit the block is `items::bores_mismatch`'s.)
        add(engine_part(catalogue, product)
            .wears(Wear::Rods)
            .for_cylinders(cylinders(&product.data.family))
            .slots(vec![in_engine(PISTONS)]));
    }
    for product in &contents.pistons {
        add(engine_part(catalogue, product)
            .bored()
            .wears(Wear::Pistons)
            .wears(Wear::Scuff)
            .for_cylinders(cylinders(&product.data.family)));
    }
    for product in &contents.head_gaskets {
        add(engine_part(catalogue, product).wears(Wear::HeadGasket));
    }
    for product in &contents.intake_manifolds {
        let mut slots = vec![mounted(in_engine(THROTTLE_BODY), &product.data.family)];
        if product.data.bosses {
            slots.push(mounted(in_engine(INJECTORS), &product.data.family));
        }
        add(engine_part(catalogue, product).slots(slots));
    }
    for product in &contents.throttle_bodies {
        add(engine_part(catalogue, product));
    }
    for product in &contents.flywheels {
        // The clutch on the flywheel: it goes with the engine.
        let clutch = mounted(slot("Clutch", Kind::Clutch, true), &product.data.family);
        add(engine_part(catalogue, product).slots(vec![clutch]));
    }
    for product in &contents.turbos {
        add(engine_part(catalogue, product).wears(Wear::Turbo));
    }
    // The rest.
    fn plain<K: EnginePart>(
        products: &[Product<K>],
        catalogue: &Catalogue,
        add: &mut impl FnMut(Def),
    ) {
        const DONE: [usize; 9] = [
            RADIATOR,
            CRANKSHAFT,
            CONNECTING_RODS,
            PISTONS,
            HEAD_GASKET,
            INTAKE_MANIFOLD,
            THROTTLE_BODY,
            FLYWHEEL,
            super::parts::TURBO,
        ];
        if !DONE.contains(&K::SLOT) {
            products
                .iter()
                .for_each(|made| add(engine_part(catalogue, made)));
        }
    }
    each_engine_part!(plain(&contents, catalogue, add));
    for product in &contents.radiators {
        let fans = on(slot("Radiator fans", Kind::Fans, false), RADIATOR_FANS);
        add(engine_part(catalogue, product).slots(vec![fans]));
    }
    for product in &contents.fans {
        let does = Does::Fans(product.data);
        add(made(catalogue, product, Kind::Fans, does).on(RADIATOR_FANS));
    }
    // "None", standing for nothing: put in where a part comes off that an engine can do without.
    // (Nothing on a turbo's mount is an empty mount.)
    for (s, kind) in catalogue
        .slots
        .iter()
        .enumerate()
        .filter(|(_, slot)| !slot.mounted)
    {
        let Some(none) = kind.none else { continue };
        let (size, mass) = rough_size(s);
        let mut def = Def::new(
            &kind.parts[none].id,
            &format!("None ({})", kind.name.to_lowercase()),
            Kind::EnginePart(s),
            Does::EnginePart {
                slot: s,
                part: none,
            },
            size,
            mass,
        );
        def.absent = true;
        add(def);
    }
    for (e, product) in contents.ecus.iter().enumerate() {
        let def = made(catalogue, product, Kind::Ecu, Does::Ecu(e));
        // A carburettor's jets and advance are knobs.
        add(if product.data.carburettor {
            def.knobs(carburettor_knobs())
        } else {
            def
        });
    }
}

/// What goes on the manifold `m` of `family`: a turbo on each branch, if it has mounts for them (a
/// V's on each bank, an inline engine's in turn), and the sensors.
pub(super) fn manifold_slots(catalogue: &Catalogue, family: &Family, m: usize) -> Vec<SlotDef> {
    let branches = family.manifolds[m].mounts();
    let mounts = (0..branches).map(|branch| {
        let name = match (branches, family.layout.is_vee(), branch) {
            (1, ..) => "Turbo".to_string(),
            (2, true, 0) => "Turbo, left bank".to_string(),
            (2, true, _) => "Turbo, right bank".to_string(),
            (2, false, 0) => "Turbo, front".to_string(),
            (2, false, _) => "Turbo, rear".to_string(),
            _ => format!("Turbo {}", branch + 1),
        };
        slot(&name, Kind::Turbo, false)
    });
    let sensors = [LAMBDA_SENSOR, EGT_PROBE].map(|s| in_engine(catalogue, s));
    mounts.chain(sensors).collect()
}

/// Every part there is: the files', the wheel that holds a rim and a tire, and the "None"s.
fn defs(catalogue: &Catalogue, contents: &Contents, panels: &[Laid], all: bool) -> Vec<PartDef> {
    let mut defs = Vec::new();
    let mut add = |def: Def| defs.push(def.done());
    shells_and_theirs(catalogue, contents, panels, &mut add);
    engine_mounts(catalogue, contents, &mut add);
    simple(catalogue, contents, &mut add);
    hubs(catalogue, contents, &mut add);
    brakes(catalogue, contents, &mut add);
    corners(catalogue, contents, all, &mut add);
    add(Def::new(
        "wheel",
        "Wheel",
        Kind::Wheel,
        Does::Wheel,
        [0.65, 0.65, 0.22],
        0.0,
    )
    .slots(vec![
        slot("Rim", Kind::Rim, true),
        slot("Tire", Kind::Tire, true),
    ]));
    for (d, product) in contents.rims.iter().enumerate() {
        add(rim(catalogue, d, product, all));
    }
    for (c, product) in contents.tires.iter().enumerate() {
        add(tire(catalogue, c, product, all));
    }
    driveline(catalogue, contents, &mut add);
    exhausts(catalogue, contents, &mut add);
    engine_parts(catalogue, contents, &mut add);
    made_parts(catalogue, &mut add);
    #[cfg(test)]
    if all {
        super::tuning::defs(catalogue, contents, &mut add);
        let made = super::tuning::shafts(catalogue, &defs);
        defs.extend(made);
    }
    defs
}

/// Whether `part` works on cams in the head: phasers or a switching cam.
pub(super) fn moves_overhead_cams(part: &Part) -> bool {
    (part.effects.iter()).any(|effect| match effect {
        Effect::Switching { .. } | Effect::Cams { wild: Some(_), .. } => true,
        // (Plain sprockets turn none.)
        Effect::Change { field, change, .. } => {
            matches!(field, Field::IntakePhasing | Field::ExhaustPhasing)
                && *change != Change::To(0.0)
        }
        _ => false,
    })
}

/// The factory engines as the trims have them, each sold whole (`engine.<code>`).
fn engines(catalogue: &Catalogue) -> Vec<Assembly> {
    let mut engines: Vec<Assembly> = Vec::new();
    for trim in &catalogue.trims {
        let Some(engine) = trim.car.find(catalogue, Kind::LongBlock) else {
            continue;
        };
        let Does::Block { family, version } = &engine.def(catalogue).does else {
            continue;
        };
        let version = &catalogue.families[*family].versions[*version];
        let id = format!("engine.{}", version.code.to_lowercase());
        if engines.iter().all(|assembly| assembly.id != id) {
            engines.push(Assembly {
                id,
                name: format!("{} {} engine", version.code, version.name),
                item: engine.clone(),
            });
        }
    }
    engines
}

/// A part made for a test of what the game can do with parts the catalogue hasn't (it
/// holds only the factory's): `id` called `name`, of `kind`, doing `does`, on `mount` (none:
/// on any slot of its kind), weighing `mass`, its knobs `knobs`. Add it with
/// `catalogue::with_parts`.
#[cfg(test)]
pub fn test_part(
    id: &str,
    name: &str,
    kind: Kind,
    does: Does,
    mount: Option<&str>,
    mass: f32,
    knobs: Vec<Knob>,
) -> PartDef {
    let mut def = Def::new(id, name, kind, does, [0.3, 0.3, 0.3], mass).knobs(knobs);
    if let Some(mount) = mount {
        def = def.on(mount);
    }
    if matches!(kind, Kind::Body(_) | Kind::Flares) {
        def = def.painted();
    }
    def.done()
}

#[cfg(test)]
mod tests {
    use crate::items::{Item, Kind};

    /// The built-in catalogue is the factory's: every part is in a trim or a factory engine,
    /// but the universal sensors, gauges and laptop, what stands for nothing (put in when a part comes off), and what's made of tube to a shape
    /// (`PartDef::made`: nobody sells it).
    #[test]
    fn every_part_is_the_factorys() {
        use super::super::parts::{EGT_PROBE, KNOCK_SENSOR, LAMBDA_SENSOR};
        let catalogue = crate::catalogue::builtin();
        let mut fitted = vec![false; catalogue.defs.len()];
        fn walk(item: &Item, fitted: &mut [bool]) {
            fitted[item.def] = true;
            for part in item.slots.iter().flatten() {
                walk(part, fitted);
            }
        }
        for trim in &catalogue.trims {
            walk(&trim.car, &mut fitted);
        }
        for assembly in &catalogue.assemblies {
            walk(&assembly.item, &mut fitted);
        }
        let other: Vec<&str> = (catalogue.defs.iter().zip(&fitted))
            .filter(|(def, fitted)| {
                let universal = matches!(
                    def.kind,
                    Kind::Gadget(_) | Kind::EnginePart(LAMBDA_SENSOR | KNOCK_SENSOR | EGT_PROBE)
                );
                !**fitted && !universal && !def.absent && !def.made()
            })
            .map(|(def, _)| def.id.as_str())
            .collect();
        assert!(other.is_empty(), "not the factory's: {other:?}");
    }
}
