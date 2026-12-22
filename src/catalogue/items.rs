//! The catalogue's part definitions and trims: the products of its files (`files`), and
//! what's still written here (the engines, their mounts and parts, the ECUs).

use std::sync::Arc;

use crate::cluster::{Cluster, Look};

use super::chassis::shells;
use super::files::{self, Contents, Product, Slots, Sort};
pub use super::parts::INTAKE_MANIFOLD;
use super::parts::{
    AIR_FILTER, BLOWER_MANIFOLD, CAM_PHASERS, CAMSHAFTS, CONNECTING_RODS, CRANKSHAFT, EGT_PROBE,
    FLYWHEEL, HEAD_GASKET, INJECTORS, KNOCK_SENSOR, LAMBDA_SENSOR, PISTONS, PORTING, ROOTS_BLOWER,
    SUPERCHARGER, THROTTLE_BODY, VALVE_SPRINGS,
};
use super::roles::{Role, on_shell};
use super::{Catalogue, DIVERTER, EXHAUST, INTERCOOLER, RADIATOR, Shared};
use crate::chassis::{GearboxKind, Tunnel};
use crate::items::{
    Aero, Assembly, Does, Kind, Knob, OVERHEAD_CAMS, PartDef, Size, SlotDef, TUNNEL, Trades,
    Variant, Wear, carburettor_knobs, chassis_knobs, damper_knobs, engine_knobs, knob, plate_knobs,
    spring_knobs, tire_knobs, wing_knobs,
};
use crate::physics::engine::hardware::CamDrive;
use crate::wheels::{Rim, TireSize};

/// Where the catalogue's engine slots are (by their places in `slots`): in the long block
/// (the crankshaft, with the connecting rods on it and the pistons on them, and the head
/// gasket; its cylinder head a slot of its own, after them), in the head (porting,
/// cams, springs, phasers), bolted onto the block (the flywheel, with the clutch on it; a
/// supercharger; after the gearbox's slot, the knock sensor), onto the head (the intake
/// manifold, with the throttle body on it and the air filter on that; the exhaust
/// manifold, a slot of its own, with its turbos, lambda sensor and EGT probe on it), or
/// in the car (the exhaust from the catalyst back, cooling, the intercooler and the
/// diverter valve).
pub const LONG_BLOCK_SLOTS: [usize; 2] = [CRANKSHAFT, HEAD_GASKET];
pub const HEAD_SLOTS: [usize; 4] = [PORTING, CAMSHAFTS, VALVE_SPRINGS, CAM_PHASERS];
pub const BLOCK_BOLT_ONS: [usize; 2] = [FLYWHEEL, SUPERCHARGER];
pub const CAR_SLOTS: [usize; 6] = [
    EXHAUST[2],
    EXHAUST[0],
    EXHAUST[1],
    RADIATOR,
    INTERCOOLER,
    DIVERTER,
];

/// `catalogue` with its part definitions (those of the products in `contents` among them),
/// the stock cars and the engines sold whole. `all`: with parts made for every entry of the
/// catalogue's lists of hardware besides, and tires in every size, for tests of what the
/// physics does with hardware the factory doesn't fit (`catalogue::with_every_variant`).
pub(super) fn with_items(
    catalogue: Catalogue,
    contents: &Contents,
    all: bool,
) -> Result<Catalogue, String> {
    let mut catalogue = catalogue;
    catalogue.defs = defs(&catalogue, contents, all);
    // A product with the id of a part from the code.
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
    let variants = (product.variants.iter())
        .map(|variant| Variant {
            name: variant.name.clone().unwrap_or_default(),
            size: K::size(&variant.size),
            mass: variant.mass,
            price: variant.price,
        })
        .collect();
    Def {
        maker: (catalogue.makers.iter()).position(|maker| maker.id == product.maker),
        mounts: product.interfaces.clone(),
        price: product.price,
        variants,
        ..Def::new(
            &product.id,
            &product.name,
            kind,
            does,
            product.packed,
            product.mass,
        )
    }
}

/// `def` in every one of `sizes` (their names with them) besides its own, for tests.
fn in_every_size(def: Def, sizes: impl Iterator<Item = (String, Size)>) -> Def {
    let mut def = def;
    for (name, size) in sizes {
        if def.variants.iter().all(|variant| variant.size != size) {
            def.variants.push(Variant {
                name,
                size,
                mass: None,
                price: None,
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
    let sizes = TireSize::all().map(|size| (size.label(), Size::Tire(size)));
    if all { in_every_size(def, sizes) } else { def }
}

/// The part a rim's file makes.
fn rim(catalogue: &Catalogue, product: &Product<files::Rim>, all: bool) -> Def {
    let def = made(catalogue, product, Kind::Rim, Does::Rim);
    let sizes = Rim::all().map(|size| (size.label(), Size::Rim(size)));
    if all { in_every_size(def, sizes) } else { def }
}

/// The simple universal parts' (seats, horns, knuckles, bushings, plates, gadgets, instrument
/// clusters): each a product in one form.
fn simple(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for product in &contents.seats {
        let kind = Kind::Seat(product.data.place);
        add(made(catalogue, product, kind, Does::Nothing));
    }
    for product in &contents.horns {
        let does = Does::Horn(product.data.sound);
        add(made(catalogue, product, Kind::Horn, does));
    }
    for product in &contents.knuckles {
        let files::Knuckle { lock, ackermann } = product.data;
        let does = Does::Knuckle { lock, ackermann };
        add(made(catalogue, product, Kind::Knuckle, does));
    }
    for product in &contents.bushings {
        let does = Does::Bushings(product.data.give);
        add(made(catalogue, product, Kind::Bushings, does));
    }
    for product in &contents.plates {
        let does = Does::Plates(product.data.camber);
        add(made(catalogue, product, Kind::Plates, does).knobs(plate_knobs()));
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

/// The parts at the corners and between them, made for a chassis: brakes, springs, dampers,
/// anti-roll bars.
fn corners(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for product in &contents.brakes {
        let does = Does::Brake(product.data);
        add(made(catalogue, product, Kind::Brake, does).wears(Wear::Pads));
    }
    for product in &contents.springs {
        add(spring(catalogue, product));
    }
    for product in &contents.dampers {
        add(damper(catalogue, product));
    }
    for product in &contents.bars {
        let does = Does::AntiRollBar {
            axle: product.data.axle as usize,
            rate: product.data.rate,
        };
        add(made(catalogue, product, Kind::AntiRollBar, does));
    }
}

/// The drive's parts: gearboxes with what goes into them, clutches, and the shafts made for
/// a chassis. The gearboxes' and clutches' places are the catalogue's (`load::hardware`
/// makes the lists of the same products).
fn driveline(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for (g, product) in contents.gearboxes.iter().enumerate() {
        let data = &product.data;
        // Its differential, unless it's inline (then the differential is at the rear
        // axle, in the rear subframe), and a centre coupling with a transfer output.
        let mut slots = vec![slot("Final drive", Kind::FinalDrive, true)];
        if let Some(id) = &data.differential {
            slots.push(stocked(slot("Differential", Kind::Differential, true), id));
        }
        if let Some(id) = &data.centre {
            slots.push(stocked(slot("Centre coupling", Kind::Centre, false), id));
        }
        // A transverse gearbox on its engine's bellhousing (it stays with its engine
        // family: they don't all turn the same way), the others on the shell.
        let def = made(catalogue, product, Kind::Gearbox, Does::Gearbox(g))
            .on(&data.mount())
            .wears(Wear::Gears)
            .slots(slots);
        add(def);
    }
    for product in &contents.final_drives {
        let files::Setting { low, high, default } = product.data.ratio;
        add(made(catalogue, product, Kind::FinalDrive, Does::FinalDrive)
            .knobs(vec![knob("Ratio", low, high, default)]));
    }
    for product in &contents.differentials {
        let limited_slip = product.data.limited_slip;
        let does = Does::Differential { limited_slip };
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
        let torque = product.data.torque;
        let does = Does::DriveShafts { torque };
        add(made(catalogue, product, Kind::DriveShafts, does).wears(Wear::Shaft));
    }
    for product in &contents.prop_shafts {
        let torque = product.data.torque;
        let does = Does::PropShaft { torque };
        add(made(catalogue, product, Kind::PropShaft, does)
            .needs(TUNNEL)
            .wears(Wear::Shaft));
    }
}

/// The place of the suspension kit `id`, which `files::parse` checked is there.
fn kit(catalogue: &Catalogue, id: &str) -> usize {
    (catalogue.suspensions.iter())
        .position(|kit| kit.id == id)
        .unwrap_or_else(|| panic!("no suspension kit {id}"))
}

fn spring(catalogue: &Catalogue, product: &Product<files::Spring>) -> Def {
    let does = Does::Spring(kit(catalogue, &product.data.kit));
    let height = product.data.height;
    made(catalogue, product, Kind::Spring, does)
        .knobs(height.map_or_else(Vec::new, |h| spring_knobs(h.low, h.high, h.default)))
}

fn damper(catalogue: &Catalogue, product: &Product<files::Damper>) -> Def {
    let kit = kit(catalogue, &product.data.kit);
    let adjustable = catalogue.suspensions[kit].adjustable;
    made(catalogue, product, Kind::Damper, Does::Damper(kit)).knobs(damper_knobs(adjustable))
}

/// For tests: the springs and dampers of every kit for every road car, those there's no file
/// for as another car's.
fn every_kit(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    let road: Vec<String> = (shells(contents).into_iter())
        .filter(|shell| !shell.data.body.open_wheels)
        .map(|shell| shell.id.clone())
        .collect();
    fn missing<K: Clone + Sort>(
        road: &[String],
        products: &[Product<K>],
        part: &str,
        kit: &str,
        mut add: impl FnMut(&Product<K>),
    ) where
        K::Size: Clone,
    {
        let find = |car: &String| {
            let id = format!("{car}.{part}.{kit}");
            products.iter().find(|product| product.id == id)
        };
        let like = road.iter().find_map(find).expect("some car's");
        for car in road.iter().filter(|car| find(car).is_none()) {
            let mut product = like.clone();
            product.id = format!("{car}.{part}.{kit}");
            product.interfaces = vec![format!("{car}.{part}")];
            add(&product);
        }
    }
    for kit in &catalogue.suspensions {
        missing(&road, &contents.springs, "spring", &kit.id, |product| {
            add(spring(catalogue, product));
        });
        missing(&road, &contents.dampers, "damper", &kit.id, |product| {
            add(damper(catalogue, product));
        });
    }
}

/// Lower case with dashes, for ids: "Low compression" is "low-compression".
fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_string()
}

struct Def {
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
}

impl Def {
    fn new(id: &str, name: &str, kind: Kind, does: Does, size: [f32; 3], mass: f32) -> Self {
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
        }
    }

    fn needs(mut self, what: &str) -> Self {
        self.needs.push(what.into());
        self
    }

    fn provides(mut self, what: &str) -> Self {
        self.provides.push(what.into());
        self
    }

    /// Goes on the mount `mount` (see `SlotDef::mount`).
    fn on(mut self, mount: &str) -> Self {
        self.mounts.push(mount.into());
        self
    }

    fn painted(mut self) -> Self {
        self.painted = true;
        self
    }

    fn wears(mut self, wear: Wear) -> Self {
        self.wear.push(wear);
        self
    }

    /// Made for an engine of `cylinders` cylinders (its wear per cylinder).
    fn for_cylinders(mut self, cylinders: usize) -> Self {
        self.cylinders = cylinders as u8;
        self
    }

    fn bored(mut self) -> Self {
        self.bores = true;
        self
    }

    fn knobs(mut self, knobs: Vec<Knob>) -> Self {
        self.knobs = knobs;
        self
    }

    fn slots(mut self, slots: Vec<SlotDef>) -> Self {
        self.slots = slots;
        self
    }

    fn done(self) -> PartDef {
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
        }
    }
}

/// A slot car workshops and tuning shops fit, taking any part of its kind.
fn slot(name: &str, kind: Kind, required: bool) -> SlotDef {
    SlotDef {
        name: name.into(),
        kind,
        required,
        mount: None,
        trades: Trades::WORKSHOP,
        stock: None,
    }
}

/// `slot` offering the mount `mount` (see `SlotDef::mount`).
fn on(slot: SlotDef, mount: &str) -> SlotDef {
    SlotDef {
        mount: Some(mount.into()),
        ..slot
    }
}

/// `slot` whose stock part is `part` (its id: see `SlotDef::stock`).
fn stocked(slot: SlotDef, part: &str) -> SlotDef {
    SlotDef {
        stock: Some(part.into()),
        ..slot
    }
}

/// `slot` fitted by the shops of `trades`.
fn by(slot: SlotDef, trades: Trades) -> SlotDef {
    SlotDef { trades, ..slot }
}

/// The mount a family's crankshafts of a stroke (m) go on, in its blocks of that stroke.
pub fn crank_mount(family: &str, stroke: f32) -> String {
    format!("{family} crankshaft, {:.1} mm stroke", stroke * 1e3)
}

/// The mount the connecting rods made for a crankshaft (its id) go on, on it.
pub fn rods_mount(crank: &str) -> String {
    format!("{crank} rods")
}

/// The mount a family's cylinder heads go on, on its blocks, and the one its exhaust
/// manifolds go on, on its heads.
pub fn head_mount(family: &str) -> String {
    format!("{family} head")
}

pub fn exhaust_mount(family: &str) -> String {
    format!("{family} exhaust ports")
}

/// The mount on a head's intake ports: the universal intake manifolds go on any.
pub fn intake_mount(family: &str) -> String {
    format!("{family} intake ports")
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
        trades: role.trades(),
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
/// car workshops swap whole engines, engine shops too.
fn engine_slot(family: &str) -> SlotDef {
    by(
        on(slot("Engine", Kind::LongBlock, true), &engine_mount(family)),
        Trades::WORKSHOP | Trades::ENGINE,
    )
}

/// The mount an engine of `family` goes on (on engine mounts made for it), and the one a
/// transverse gearbox of a bellhousing pattern goes on (on an engine of that pattern).
/// What engine mounts for `family` are called (and, slugged, the end of their ids):
/// by its bellhousing pattern (`K-series`), or where families share the pattern, by the
/// family's own first word (`D-series`), so each family's mounts are their own.
fn mounts_name(catalogue: &Catalogue, family: usize) -> String {
    let made = &catalogue.families[family];
    let shared = (catalogue.families.iter().enumerate())
        .any(|(f, other)| f != family && other.bellhousing == made.bellhousing);
    if shared {
        made.name
            .split(' ')
            .next()
            .unwrap_or(&made.name)
            .to_string()
    } else {
        made.bellhousing.clone()
    }
}

pub fn engine_mount(family: &str) -> String {
    format!("{family} engine")
}

pub fn bellhousing_mount(pattern: &str) -> String {
    format!("{pattern} bellhousing")
}

/// What a set of engine mounts weighs (kg).
const ENGINE_MOUNTS_MASS: f32 = 5.0;

/// Engine mounts for every engine family that fits a chassis' bay
/// (`<id>.engine-mounts.<family>`: the subframe's mounting points on one side, the family's
/// on the other), for swaps between the factory engines.
fn engine_mounts(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for (shell, chassis) in shells(contents).into_iter().zip(&catalogue.chassis) {
        let id = &shell.id;
        for (f, family) in catalogue.families.iter().enumerate() {
            if chassis.fit_in(catalogue, f, &chassis.bay).is_err() {
                continue;
            }
            let short = mounts_name(catalogue, f);
            add(Def::new(
                &format!("{id}.engine-mounts.{}", slug(&short)),
                &format!("{short} engine mounts"),
                Kind::EngineMounts,
                Does::EngineMounts { family: f },
                [0.5, 0.3, 0.2],
                ENGINE_MOUNTS_MASS,
            )
            .on(&format!("{id}.engine-mounts"))
            .slots(vec![engine_slot(&family.name)]));
        }
    }
}

/// The shells, and the parts made for one alone: panels, flares, sound deadening, subframes,
/// floor tunnels.
fn shells_and_theirs(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    for (c, shell) in shells(contents).into_iter().enumerate() {
        let def = made(catalogue, shell, Kind::Chassis, Does::Chassis(c))
            .painted()
            .knobs(chassis_knobs())
            .slots(shell_slots(&shell.data.slots));
        add(match shell.data.drive.tunnel {
            Tunnel::Factory => def.provides(TUNNEL),
            _ => def,
        });
    }
    for product in &contents.panels {
        let files::Panel {
            panel, air, arch, ..
        } = &product.data;
        let angle = air.as_ref().and_then(|air| air.angle);
        let does = match (arch, air) {
            (Some(wider), _) => Does::Arch { wider: *wider },
            (None, air) => Does::Body(air.as_ref().map_or(Aero::default(), |air| Aero {
                drag: air.drag,
                downforce: air.downforce,
                ground: air.ground,
                wing: angle.is_some(),
            })),
        };
        let knobs = angle.map(|angle| wing_knobs(angle.low, angle.high, angle.default));
        add(made(catalogue, product, Kind::Body(*panel), does)
            .painted()
            .knobs(knobs.unwrap_or_default())
            .slots(own_slots(&product.data.slots)));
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
            mount: data.slots.get(Role::RearDifferential).is_some(),
            linkage: data.linkage,
            wider: data.wider,
        };
        add(made(catalogue, product, Kind::RearSubframe, does).slots(own_slots(&data.slots)));
    }
    for product in &contents.tunnels {
        add(made(catalogue, product, Kind::Tunnel, Does::Tunnel).provides(TUNNEL));
    }
}

/// What's made for each engine of `family` to go inside its blocks (`slot` makes an
/// engine shop's slot of a catalogue engine slot), of the kinds the factory fits
/// (`factory`): per stroke its crankshafts (on the blocks' mount for the stroke), each with
/// its rods (on the crank's own mount), per bore its pistons (in the bore sizes, made for
/// the bore: `items::pistons_for`, the rule `items::bores_mismatch` holds). Versions
/// sharing a stroke share cranks and rods, sharing a bore pistons, named by the first's
/// code: "K20 crankshaft", "K20 cast connecting rods", "K20 pistons, stock (cast)".
fn insides(
    catalogue: &Catalogue,
    factory: &Factory,
    family: &crate::physics::engine::families::Family,
    slot: &dyn Fn(usize) -> SlotDef,
) -> Vec<Def> {
    let cylinders = family
        .versions
        .first()
        .map_or(4, |v| v.block.cylinders as usize);
    let mut defs = Vec::new();
    let mut seen = Vec::new();
    for version in &family.versions {
        let (code, stroke) = (version.code.to_lowercase(), version.block.stroke);
        if seen.contains(&stroke.to_bits()) {
            continue;
        }
        seen.push(stroke.to_bits());
        let (size, mass) = engine_part_size("Crankshaft");
        let (rods_size, rods_mass) = engine_part_size("Connecting rods");
        for (c, crank) in catalogue.slots[CRANKSHAFT].parts.iter().enumerate() {
            if !factory.fits(CRANKSHAFT, c) {
                continue;
            }
            let id = format!("crankshaft.{code}.{}", slug(&crank.name));
            let stock = c == catalogue.slots[CRANKSHAFT].stock;
            let made = if stock {
                String::new()
            } else {
                format!("{} ", crank.name.to_lowercase())
            };
            let rods = on(slot(CONNECTING_RODS), &rods_mount(&id));
            defs.push(
                Def::new(
                    &id,
                    &format!("{} {made}crankshaft", version.code),
                    Kind::EnginePart(CRANKSHAFT),
                    Does::EnginePart {
                        slot: CRANKSHAFT,
                        part: c,
                    },
                    size,
                    mass,
                )
                .on(&crank_mount(&family.name, stroke))
                .wears(Wear::Bearings)
                .for_cylinders(cylinders)
                .slots(vec![rods]),
            );
            let made_for = if stock {
                String::new()
            } else {
                format!(" for the {} crank", crank.name.to_lowercase())
            };
            for (r, rods) in catalogue.slots[CONNECTING_RODS].parts.iter().enumerate() {
                if !factory.fits(CONNECTING_RODS, r) {
                    continue;
                }
                defs.push(
                    Def::new(
                        &format!(
                            "connecting-rods.{code}.{}.{}",
                            slug(&crank.name),
                            slug(&rods.name)
                        ),
                        &format!(
                            "{} {} connecting rods{made_for}",
                            version.code,
                            rods.name.to_lowercase()
                        ),
                        Kind::EnginePart(CONNECTING_RODS),
                        Does::EnginePart {
                            slot: CONNECTING_RODS,
                            part: r,
                        },
                        rods_size,
                        rods_mass,
                    )
                    .on(&rods_mount(&id))
                    .wears(Wear::Rods)
                    .for_cylinders(cylinders)
                    .slots(vec![slot(PISTONS)]),
                );
            }
        }
    }
    let mut seen = Vec::new();
    for version in &family.versions {
        let (code, bore) = (version.code.to_lowercase(), version.block.bore);
        if seen.contains(&bore.to_bits()) {
            continue;
        }
        seen.push(bore.to_bits());
        let (size, mass) = engine_part_size("Pistons");
        for (p, pistons) in catalogue.slots[PISTONS].parts.iter().enumerate() {
            if !factory.fits(PISTONS, p) {
                continue;
            }
            defs.push(
                Def::new(
                    &format!("pistons.{code}.{}", slug(&pistons.name)),
                    &format!("{} pistons, {}", version.code, pistons.name.to_lowercase()),
                    Kind::EnginePart(PISTONS),
                    Does::EnginePart {
                        slot: PISTONS,
                        part: p,
                    },
                    size,
                    mass,
                )
                .on(&crate::items::pistons_for(&family.name, bore))
                .bored()
                .wears(Wear::Pistons)
                .wears(Wear::Scuff)
                .for_cylinders(cylinders),
            );
        }
    }
    defs
}

/// The box a part of the catalogue's engine slot `slot` is packed in (m) and its mass
/// (kg), roughly.
fn engine_part_size(name: &str) -> ([f32; 3], f32) {
    match name {
        "Pistons" => ([0.4, 0.3, 0.15], 2.0),
        "Crankshaft" => ([0.6, 0.2, 0.2], 14.0),
        "Connecting rods" => ([0.4, 0.3, 0.15], 3.0),
        "Head gasket" => ([0.5, 0.2, 0.02], 0.3),
        "Camshafts" => ([0.6, 0.1, 0.1], 4.0),
        "Valve springs" | "Cam phasers" => ([0.3, 0.2, 0.1], 1.5),
        "Intake manifold" => ([0.5, 0.3, 0.25], 4.0),
        "Air filter" => ([0.3, 0.3, 0.2], 1.0),
        "Throttle body" => ([0.15, 0.15, 0.15], 1.0),
        super::TURBO_SLOT | super::SUPERCHARGER_SLOT | super::ROOTS => ([0.35, 0.3, 0.3], 9.0),
        "Intercooler" => ([0.7, 0.2, 0.1], 5.0),
        "Diverter valve" => ([0.12, 0.1, 0.1], 0.4),
        "Catalyst" => ([0.5, 0.2, 0.2], 5.0),
        "Silencer" => ([0.6, 0.35, 0.2], 7.0),
        "Exhaust pipe" => ([1.5, 0.15, 0.15], 6.0),
        "Radiator" => ([0.7, 0.1, 0.45], 6.0),
        "Flywheel" => ([0.3, 0.3, 0.05], 8.0),
        "Porting" => ([0.3, 0.2, 0.1], 0.5),
        "Lambda sensor" => ([0.15, 0.05, 0.05], 0.1),
        "Injectors" => ([0.3, 0.15, 0.1], 0.5),
        "Knock sensor" => ([0.06, 0.04, 0.04], 0.1),
        "EGT probe" => ([0.15, 0.03, 0.03], 0.1),
        _ => ([0.3, 0.3, 0.3], 3.0),
    }
}

/// What the factory fits of the catalogue's lists that parts are made from: the engine
/// parts (`(slot, part)` in the catalogue's `slots`) and exhaust manifolds (`(family,
/// manifold)`) of every version's preset and what the trims have in the car's own places.
/// Only these are made as parts: the lists' other entries are the engine model's, for parts
/// to come. `all`: everything counts as fitted, for tests
/// (`catalogue::with_every_variant`).
struct Factory {
    parts: Vec<(usize, usize)>,
    manifolds: Vec<(usize, usize)>,
    all: bool,
}

impl Factory {
    fn of(catalogue: &Catalogue, contents: &Contents, all: bool) -> Self {
        let mut parts = Vec::new();
        let mut manifolds = Vec::new();
        for (f, family) in catalogue.families.iter().enumerate() {
            for version in &family.versions {
                parts.extend(version.preset.chosen.iter().copied().enumerate());
                manifolds.push((f, version.preset.manifold));
            }
        }
        for (_, pick) in contents.trims.iter().flat_map(|trim| &trim.parts.0) {
            for s in CAR_SLOTS {
                let made = catalogue.slots[s].parts.iter();
                let mut ids = made.map(|part| engine_part_id(&catalogue.slots[s].name, &part.name));
                parts.extend(ids.position(|id| id == pick.part).map(|p| (s, p)));
            }
        }
        Self {
            parts,
            manifolds,
            all,
        }
    }

    /// Whether the factory fits part `part` of the catalogue's engine slot `slot`.
    fn fits(&self, slot: usize, part: usize) -> bool {
        self.all || self.parts.contains(&(slot, part))
    }

    /// Whether the factory fits the manifold `manifold` of the family `family`.
    fn fits_manifold(&self, family: usize, manifold: usize) -> bool {
        self.all || self.manifolds.contains(&(family, manifold))
    }
}

/// Every part there is: the factory's (what the trims and factory engines are built of,
/// with engine mounts for swaps between the factory engines), and the universal sensors,
/// gauges and the laptop.
fn defs(catalogue: &Catalogue, contents: &Contents, all: bool) -> Vec<PartDef> {
    let factory = Factory::of(catalogue, contents, all);
    let mut defs = Vec::new();
    let mut add = |def: Def| defs.push(def.done());
    shells_and_theirs(catalogue, contents, &mut add);
    engine_mounts(catalogue, contents, &mut add);
    simple(catalogue, contents, &mut add);
    corners(catalogue, contents, &mut add);
    if all {
        every_kit(catalogue, contents, &mut add);
    }
    add(Def::new(
        "wheel",
        "Wheel",
        Kind::Wheel,
        Does::Wheel,
        [0.65, 0.65, 0.22],
        0.0,
    )
    .slots(vec![
        by(slot("Rim", Kind::Rim, true), Trades::TIRE),
        by(slot("Tire", Kind::Tire, true), Trades::TIRE),
    ]));
    for product in &contents.rims {
        add(rim(catalogue, product, all));
    }
    for (c, product) in contents.tires.iter().enumerate() {
        add(tire(catalogue, c, product, all));
    }
    driveline(catalogue, contents, &mut add);
    // The factory versions' ECUs.
    for (e, ecu) in catalogue.ecus.iter().enumerate() {
        if ecu.factory.is_none() && !factory.all {
            continue;
        }
        // A carburettor (on its intake manifold, with the distributor) is bigger and
        // heavier than a box of electronics; its jets and advance are knobs.
        let def = if ecu.model.carburettor {
            Def::new(
                &ecu.id,
                &ecu.name,
                Kind::Ecu,
                Does::Ecu(e),
                [0.3, 0.3, 0.2],
                6.0,
            )
            .knobs(carburettor_knobs())
        } else {
            Def::new(
                &ecu.id,
                &ecu.name,
                Kind::Ecu,
                Does::Ecu(e),
                [0.25, 0.2, 0.05],
                1.0,
            )
        };
        add(def);
    }
    // Engine part slots: what's inside the block and head is the engine shop's work, the
    // bolt-ons car workshops' and tuning shops'.
    let inside = |s: usize| {
        by(
            slot(&catalogue.slots[s].name, Kind::EnginePart(s), true),
            Trades::ENGINE,
        )
    };
    let bolted = |s: usize| slot(&catalogue.slots[s].name, Kind::EnginePart(s), true);
    for (f, family) in catalogue.families.iter().enumerate() {
        for (v, version) in family.versions.iter().enumerate() {
            let size = [family.length, family.width, family.height];
            // The engine: the block with its insides and head, the flywheel and a
            // supercharger on it (the head carries the rest).
            // The crankshaft (the rods on it, the pistons on them) for its stroke, the head
            // gasket.
            let mut slots = vec![
                on(
                    inside(CRANKSHAFT),
                    &crank_mount(&family.name, version.block.stroke),
                ),
                inside(HEAD_GASKET),
            ];
            debug_assert_eq!(LONG_BLOCK_SLOTS, [CRANKSHAFT, HEAD_GASKET]);
            slots.push(by(
                on(
                    slot("Cylinder head", Kind::Head, true),
                    &head_mount(&family.name),
                ),
                Trades::ENGINE,
            ));
            slots.extend(BLOCK_BOLT_ONS.map(bolted));
            // A transverse gearbox of its bellhousing's pattern on it (not engine shop work).
            slots.push(on(
                slot("Gearbox", Kind::Gearbox, false),
                &bellhousing_mount(&family.bellhousing),
            ));
            // The knock sensor (after the gearbox: older slots keep their places).
            slots.push(bolted(KNOCK_SENSOR));
            let def = Def::new(
                &version.code.to_lowercase(),
                &format!("{} {} long block", version.code, version.name),
                Kind::LongBlock,
                Does::Block {
                    family: f,
                    version: v,
                },
                size,
                0.7 * family.mass,
            )
            .bored()
            .knobs(engine_knobs())
            .on(&engine_mount(&family.name))
            .slots(slots);
            add(def);
        }
        for (h, head) in family.heads.iter().enumerate() {
            // Its valvetrain inside, the intake and exhaust manifolds on its ports.
            let mut slots = HEAD_SLOTS.map(inside).to_vec();
            slots.push(on(bolted(INTAKE_MANIFOLD), &intake_mount(&family.name)));
            slots.push(on(
                slot("Exhaust manifold", Kind::Manifold, true),
                &exhaust_mount(&family.name),
            ));
            let mut def = Def::new(
                &head.id,
                &head.name,
                Kind::Head,
                Does::Head { family: f, head: h },
                [family.length.max(0.5), 0.3, 0.25],
                0.18 * family.mass,
            )
            .on(&head_mount(&family.name))
            .wears(Wear::Valves)
            .for_cylinders(
                family
                    .versions
                    .first()
                    .map_or(4, |v| v.block.cylinders as usize),
            )
            .slots(slots);
            if head.valvetrain.drive != CamDrive::Ohv {
                def = def.provides(OVERHEAD_CAMS);
            }
            add(def);
        }
        for def in insides(catalogue, &factory, family, &inside) {
            add(def);
        }
    }
    for (f, family) in catalogue.families.iter().enumerate() {
        let cylinders = family.versions.first().map_or(4, |v| v.block.cylinders) as f32;
        for (m, made) in family.manifolds.iter().enumerate() {
            if !factory.fits_manifold(f, m) {
                continue;
            }
            // A turbo mount on each branch: a V's on each bank, an inline engine's in turn.
            let branches = made.mounts();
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
            // Cast iron, heavier with a turbine flange; a pair as long as the engine.
            let mass = 1.5 * cylinders * if made.mounts { 1.3 } else { 1.0 };
            let size = [family.length.max(0.5), 0.35, 0.3];
            add(Def::new(
                &made.id,
                &made.name,
                Kind::Manifold,
                Does::Manifold {
                    family: f,
                    manifold: m,
                },
                size,
                mass,
            )
            .on(&exhaust_mount(&family.name))
            .slots(
                mounts
                    .chain([bolted(LAMBDA_SENSOR), bolted(EGT_PROBE)])
                    .collect(),
            ));
        }
    }
    for (s, kind) in catalogue.slots.iter().enumerate() {
        // The pistons, cranks and rods are made per engine (`insides`).
        if [PISTONS, CRANKSHAFT, CONNECTING_RODS].contains(&s) {
            continue;
        }
        let (size, mass) = engine_part_size(&kind.name);
        for (p, part) in kind.parts.iter().enumerate() {
            // Nothing on a mount is an empty mount.
            if kind.mounted && p == kind.stock {
                continue;
            }
            // What the factory fits, the sensors (universal), and "None" (standing for
            // nothing, put in when a part comes off).
            let sensor = [LAMBDA_SENSOR, KNOCK_SENSOR, EGT_PROBE].contains(&s);
            if !factory.fits(s, p) && !sensor && part.name != "None" {
                continue;
            }
            let slot_kind = if kind.mounted {
                Kind::Turbo
            } else {
                Kind::EnginePart(s)
            };
            // A set of injectors is named by its engine's code or its flow: "B16 injectors",
            // "440 cc/min injectors"; a turbo by its compressor wheel: "53 mm turbo".
            let name = if s == INJECTORS && part.name != "None" {
                format!("{} injectors", part.name)
            } else if kind.mounted {
                format!("{} turbo", part.name)
            } else {
                format!("{} ({})", part.name, kind.name.to_lowercase())
            };
            let mut def = Def::new(
                &engine_part_id(&kind.name, &part.name),
                &name,
                slot_kind,
                Does::EnginePart { slot: s, part: p },
                size,
                mass,
            )
            // The throttle body on the intake manifold, the air filter on the throttle body.
            .slots(match s {
                // The injectors in the intake manifold's runners; the blower manifold
                // carries the Roots blower.
                INTAKE_MANIFOLD if p == BLOWER_MANIFOLD => vec![
                    bolted(THROTTLE_BODY),
                    bolted(INJECTORS),
                    bolted(ROOTS_BLOWER),
                ],
                INTAKE_MANIFOLD => vec![bolted(THROTTLE_BODY), bolted(INJECTORS)],
                THROTTLE_BODY => vec![bolted(AIR_FILTER)],
                // The clutch on the flywheel: it goes with the engine.
                FLYWHEEL => vec![slot("Clutch", Kind::Clutch, true)],
                _ => Vec::new(),
            });
            // "None": no supercharger, no intercooler, no catalyst.
            def.absent = part.name == "None";
            // What wears in the engine sits on the part it's in.
            def.wear = match kind.name.as_str() {
                _ if def.absent => None,
                "Head gasket" => Some(Wear::HeadGasket),
                _ if kind.mounted => Some(Wear::Turbo),
                _ => None,
            }
            .into_iter()
            .collect();
            // Phasers and switching cams turn or rock cams in the head.
            if moves_overhead_cams(part) {
                def.needs.push(OVERHEAD_CAMS.into());
            }
            add(def);
        }
    }
    defs
}

/// Whether `part` works on cams in the head: phasers or a switching cam.
fn moves_overhead_cams(part: &crate::physics::engine::parts::Part) -> bool {
    use crate::physics::engine::parts::{Effect, Field};
    (part.effects.iter()).any(|effect| match effect {
        Effect::Switching { .. } => true,
        Effect::Change { field, .. } => {
            matches!(field, Field::IntakePhasing | Field::ExhaustPhasing)
        }
        _ => false,
    })
}

/// The id of the part called `part` of the catalogue's engine slot called `slot`. (The turbos
/// and superchargers keep their parts' ids from when they shared a slot: saved cars have
/// them.)
fn engine_part_id(slot: &str, part: &str) -> String {
    let prefix = match slot {
        super::TURBO_SLOT | super::SUPERCHARGER_SLOT => "turbocharger".to_string(),
        name => slug(name),
    };
    format!("{prefix}.{}", slug(part))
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
    /// but engine mounts (for swaps between the factory engines), the universal sensors,
    /// gauges and laptop, and what stands for nothing (put in when a part comes off).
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
                    Kind::EngineMounts
                        | Kind::Gadget(_)
                        | Kind::EnginePart(LAMBDA_SENSOR | KNOCK_SENSOR | EGT_PROBE)
                );
                !**fitted && !universal && !def.absent
            })
            .map(|(def, _)| def.id.as_str())
            .collect();
        assert!(other.is_empty(), "not the factory's: {other:?}");
    }
}
