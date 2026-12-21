//! The built-in catalogue's part definitions and trims: everything the hot hatch is
//! built of, and what can go onto it.

use std::sync::Arc;

use crate::cluster::{Cluster, Look};
use crate::physics::engine::parts::Parts;

use super::chassis::{Car, Wide};
use super::files::{self, Contents, Product, Sort};
pub use super::parts::INTAKE_MANIFOLD;
use super::parts::{
    AIR_FILTER, BLOWER_MANIFOLD, CAM_PHASERS, CAMSHAFTS, CONNECTING_RODS, CRANKSHAFT, EGT_PROBE,
    FLYWHEEL, HEAD_GASKET, INJECTORS, KNOCK_SENSOR, LAMBDA_SENSOR, PISTONS, PORTING, ROOTS_BLOWER,
    SUPERCHARGER, THROTTLE_BODY, VALVE_SPRINGS,
};
use super::{Catalogue, DIVERTER, EXHAUST, INTERCOOLER, RADIATOR, Shared};
use crate::chassis::{CarBuild, Chassis, Gearbox, GearboxKind, Tunnel};
use crate::items::{
    Aero, Assembly, Does, Gadget, Horn, Item, Kind, Knob, OVERHEAD_CAMS, Panel, PartDef, Seat,
    Size, SlotDef, TUNNEL, Trades, Trim, Variant, Wear, assemble, carburettor_knobs, chassis_knobs,
    damper_knobs, engine_knobs, knob, plate_knobs, spring_knobs, tire_knobs, wing_knobs,
};
use crate::physics::brakes::Brake;
use crate::physics::drivetrain::{Differential, FRONT_SHAFTS, PROP_SHAFT, REAR_SHAFTS};
use crate::physics::engine::hardware::CamDrive;
use crate::wheels::{Rim, TireSize, Wheel};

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
    cars: &[Car],
    contents: &Contents,
    all: bool,
) -> Result<Catalogue, String> {
    let mut catalogue = catalogue;
    catalogue.defs = defs(&catalogue, cars, contents, all);
    // A product with the id of a part from the code.
    for (id, file) in contents.ids() {
        if catalogue.defs.iter().filter(|def| def.id == id).count() > 1 {
            return Err(format!("{file}: there's another part {id}"));
        }
    }
    let shared: Shared = Arc::new(catalogue.clone());
    catalogue.trims = trims(&shared, cars);
    catalogue.assemblies = engines(&catalogue);
    Ok(catalogue)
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

/// What a chassis' body is called where it differs: the lid at the back and the spoiler
/// on it, whether there's a rear bench behind the front seats, and whether it has rear
/// doors (a four-door).
#[derive(Clone, Copy)]
pub(super) struct Layout {
    /// The lid at the front: a bonnet, or a rear-engined car's front trunk lid.
    pub(super) bonnet: &'static str,
    pub(super) lid: &'static str,
    pub(super) spoiler: &'static str,
    pub(super) rear_bench: bool,
    pub(super) rear_doors: bool,
    /// A single-seat formula car: no doors, fenders, lid, bumpers or skirts (its sidepods
    /// are the shell's), one seat; its body a nose (the front bumper's place) with the
    /// front wing on it (the lip's), an engine cover (the bonnet's), mirrors, the rear wing
    /// and the diffuser on the shell.
    pub(super) formula: bool,
}

impl Layout {
    pub(super) const HATCH: Self = Self {
        bonnet: "Bonnet",
        lid: "Hatch",
        spoiler: "Roof spoiler",
        rear_bench: true,
        rear_doors: false,
        formula: false,
    };
    /// A boot lid behind the cabin.
    pub(super) const COUPE: Self = Self {
        lid: "Boot lid",
        spoiler: "Boot spoiler",
        ..Self::HATCH
    };
    /// An open two-seater.
    pub(super) const ROADSTER: Self = Self {
        rear_bench: false,
        ..Self::COUPE
    };
}

/// A chassis' slots: body (what goes on a panel hangs on it: see `panel_slots`), seats, a
/// wheel, brake, spring and damper at each corner, anti-roll bars, the drivetrain, the
/// exhaust after the manifold, cooling, the ECU and the engine. Each offers the chassis'
/// own mount (`<id>.<part>`) where parts are made for the chassis.
fn chassis_slots(catalogue: &Catalogue, car: &Car) -> Vec<SlotDef> {
    let (made, layout) = (&car.chassis, &car.layout);
    let id = made.name.to_lowercase();
    let own = |name: &str, kind: Kind, required: bool, part: &str| {
        on(slot(name, kind, required), &format!("{id}.{part}"))
    };
    let body = |name: &str, panel, part: &str| own(name, Kind::Body(panel), false, part);
    let mut slots = if layout.formula {
        vec![
            body("Nose", Panel::FrontBumper, "front-bumper"),
            body("Engine cover", Panel::Bonnet, "bonnet"),
            body("Left mirror", Panel::Mirror, "mirror"),
            body("Right mirror", Panel::Mirror, "mirror"),
            body("Rear wing", Panel::RearSpoiler, "rear-spoiler"),
            body("Diffuser", Panel::Diffuser, "diffuser"),
            slot("Driver's seat", Kind::Seat(Seat::Front), true),
        ]
    } else {
        formed_body(layout, body)
    };
    slots.extend(running_gear(catalogue, made, layout, own));
    slots
}

/// A road car's body slots and seats (see `chassis_slots`).
fn formed_body(layout: &Layout, body: impl Fn(&str, Panel, &str) -> SlotDef) -> Vec<SlotDef> {
    let mut slots = vec![
        body("Front bumper", Panel::FrontBumper, "front-bumper"),
        body(layout.bonnet, Panel::Bonnet, "bonnet"),
        body("Left fender", Panel::Fender, "fender"),
        body("Right fender", Panel::Fender, "fender"),
        body("Left door", Panel::Door, "door"),
        body("Right door", Panel::Door, "door"),
    ];
    if layout.rear_doors {
        slots.extend([
            body("Left rear door", Panel::RearDoor, "rear-door"),
            body("Right rear door", Panel::RearDoor, "rear-door"),
        ]);
    }
    slots.extend([
        body("Left side skirt", Panel::SideSkirt, "side-skirt"),
        body("Right side skirt", Panel::SideSkirt, "side-skirt"),
        body(layout.lid, Panel::Hatch, "hatch"),
        body("Rear bumper", Panel::RearBumper, "rear-bumper"),
        slot("Driver's seat", Kind::Seat(Seat::Front), true),
        slot("Passenger seat", Kind::Seat(Seat::Front), false),
    ]);
    if layout.rear_bench {
        slots.push(slot("Rear bench", Kind::Seat(Seat::RearBench), false));
    }
    slots
}

/// A chassis' slots below the body and seats: the corners, bars, drivetrain, subframes,
/// welded parts and the car's engine parts and ECU (see `chassis_slots`).
fn running_gear(
    catalogue: &Catalogue,
    made: &Chassis,
    layout: &Layout,
    own: impl Fn(&str, Kind, bool, &str) -> SlotDef,
) -> Vec<SlotDef> {
    let mut slots = Vec::new();
    for corner in crate::items::CORNERS {
        slots.push(by(
            slot(&format!("Wheel, {corner}"), Kind::Wheel, true),
            Trades::TIRE,
        ));
        slots.push(own(&format!("Brake, {corner}"), Kind::Brake, true, "hub"));
        // The knuckle the brake's caliper bolts to, at the steered corners.
        if corner.starts_with("front") {
            slots.push(slot(
                &format!("Steering knuckle, {corner}"),
                Kind::Knuckle,
                true,
            ));
        }
        slots.push(own(
            &format!("Spring, {corner}"),
            Kind::Spring,
            true,
            "spring",
        ));
        slots.push(own(
            &format!("Damper, {corner}"),
            Kind::Damper,
            true,
            "damper",
        ));
    }
    let gearbox = catalogue.gearboxes[made.gearbox].kind;
    slots.extend([
        own(
            "Front anti-roll bar",
            Kind::AntiRollBar,
            true,
            "anti-roll-bar.front",
        ),
        own(
            "Rear anti-roll bar",
            Kind::AntiRollBar,
            true,
            "anti-roll-bar.rear",
        ),
    ]);
    // An inline gearbox or a transaxle hangs on the shell (its transmission mount), joined
    // to the engine by the bellhousing (`items::drivetrain_misfit`); a transverse one hangs
    // on the engine.
    if gearbox != GearboxKind::Transverse {
        slots.push(on(
            slot("Gearbox", Kind::Gearbox, true),
            &gearbox_mount(gearbox),
        ));
    }
    // The front drive shafts, where the gearbox sits across the car and drives the front;
    // behind a rear transaxle with a prop shaft forward, a front differential and its
    // shafts (all-wheel drive: `transaxle_awd`).
    if gearbox == GearboxKind::Transverse {
        slots.push(own(
            "Front drive shafts",
            Kind::DriveShafts,
            true,
            "drive-shafts",
        ));
    }
    if transaxle_awd(catalogue, made) {
        slots.push(slot("Front differential", Kind::Differential, false));
        slots.push(own(
            "Front drive shafts",
            Kind::DriveShafts,
            false,
            "drive-shafts",
        ));
    }
    // The engine on its mounts on the front subframe (or an engine subframe's at the rear).
    slots.push(own(
        "Front subframe",
        Kind::FrontSubframe,
        true,
        "front-subframe",
    ));
    slots.push(own(
        "Rear subframe",
        Kind::RearSubframe,
        true,
        "rear-subframe",
    ));
    // A prop shaft along the floor's tunnel (one welded in where the floor has none, at
    // a chassis shop).
    if made.tunnel == Tunnel::Kit {
        slots.push(by(
            own("Floor tunnel", Kind::Tunnel, false, "tunnel"),
            Trades::CHASSIS,
        ));
    }
    // Flares welded onto the rear quarters (wider rear arches; open wheels have none).
    if !layout.formula {
        slots.push(by(
            own("Rear flares", Kind::Flares, false, "flares.rear"),
            Trades::CHASSIS,
        ));
    }
    if made.tunnel != Tunnel::Never {
        slots.push(own("Prop shaft", Kind::PropShaft, false, "prop-shaft"));
    }
    for s in CAR_SLOTS {
        slots.push(slot(&catalogue.slots[s].name, Kind::EnginePart(s), true));
    }
    slots.push(slot("ECU", Kind::Ecu, true));
    slots.extend(gadget_slots());
    // A horn on every road car (not the race car); any horn fits. Sound deadening made for
    // the chassis, likewise, and the suspension's bushings (any car's; the race car's arms
    // are on rod ends).
    if !layout.formula {
        slots.push(slot("Horn", Kind::Horn, true));
        slots.push(own(
            "Sound deadening",
            Kind::Deadening,
            true,
            "sound-deadening",
        ));
        slots.push(slot("Suspension bushings", Kind::Bushings, true));
        // In place of the front top mounts: any road car's, none from the factory but
        // a drift trim's.
        slots.push(slot("Camber and caster plates", Kind::Plates, false));
    }
    // The instrument cluster in the dashboard's standard slot: any cluster fits.
    slots.push(slot("Instrument cluster", Kind::Cluster, true));
    slots
}

/// Whether `chassis`' factory gearbox is a transaxle at the rear with a floor for a prop
/// shaft forward: all-wheel drive takes a front differential and front drive shafts on
/// the shell (the Shrike's).
fn transaxle_awd(catalogue: &Catalogue, chassis: &Chassis) -> bool {
    catalogue.gearboxes[chassis.gearbox].kind == GearboxKind::Transaxle
        && chassis.tunnel != Tunnel::Never
}

/// Every chassis' slots for gadgets (`Gadget`): a tire temperature sensor at each corner,
/// a gauge of each kind on the dashboard, and the laptop. All optional, fitted by car
/// workshops and tuning shops.
fn gadget_slots() -> Vec<SlotDef> {
    let mut slots: Vec<SlotDef> = (crate::items::CORNERS.iter())
        .map(|corner| {
            slot(
                &format!("Tire temperature sensor, {corner}"),
                Kind::Gadget(Gadget::TireSensor),
                false,
            )
        })
        .collect();
    slots.extend([
        slot(
            "Tire temperature gauge",
            Kind::Gadget(Gadget::TireGauge),
            false,
        ),
        slot("Lambda gauge", Kind::Gadget(Gadget::LambdaGauge), false),
        slot("Knock light", Kind::Gadget(Gadget::KnockLight), false),
        slot("Laptop", Kind::Gadget(Gadget::Laptop), false),
        slot("Boost gauge", Kind::Gadget(Gadget::BoostGauge), false),
        slot("EGT gauge", Kind::Gadget(Gadget::EgtGauge), false),
    ]);
    slots
}

/// The slot on engine mounts for an engine of `family` (a long block with what's on it):
/// car workshops swap whole engines, engine shops too.
fn engine_slot(family: &str) -> SlotDef {
    by(
        on(slot("Engine", Kind::LongBlock, true), &engine_mount(family)),
        Trades::WORKSHOP | Trades::ENGINE,
    )
}

/// The slot for engine mounts on a subframe of `chassis` (the front one, or an engine
/// subframe: the same mounting points).
fn mounts_slot(chassis: &str) -> SlotDef {
    on(
        by(
            slot("Engine mounts", Kind::EngineMounts, false),
            Trades::WORKSHOP | Trades::ENGINE,
        ),
        &format!("{}.engine-mounts", chassis.to_lowercase()),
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

/// Masses (kg) of a front subframe and of a set of engine mounts.
const FRONT_SUBFRAME_MASS: f32 = 22.0;
const ENGINE_MOUNTS_MASS: f32 = 5.0;

/// `chassis`' front subframe (`<id>.front-subframe`, with its slot for engine mounts; a
/// wide-track one where the car has those, `<id>.front-subframe.wide`) and
/// engine mounts for every engine family that fits its bay (`<id>.engine-mounts.<family>`:
/// the subframe's mounting points on one side, the family's on the other), for swaps
/// between the factory engines.
fn front_defs(catalogue: &Catalogue, car: &Car, add: &mut impl FnMut(Def)) {
    let chassis = &car.chassis;
    let name = &chassis.name;
    let id = name.to_lowercase();
    let subframe = |part: String, title: &str, linkage, wide: Option<Wide>| {
        Def::new(
            &part,
            title,
            Kind::FrontSubframe,
            Does::FrontSubframe {
                linkage,
                wider: wide.map_or(0.0, |wide| wide.track[0]),
            },
            [1.2, 0.9, 0.3],
            wide.map_or(FRONT_SUBFRAME_MASS, |wide| wide.mass[0]),
        )
        .on(&format!("{id}.front-subframe"))
        .slots(vec![mounts_slot(name)])
    };
    let factory = car.linkages[0];
    add(subframe(
        format!("{id}.front-subframe"),
        "Front subframe",
        factory,
        None,
    ));
    if let Some(wide) = car.wide {
        add(subframe(
            format!("{id}.front-subframe.wide"),
            "Wide-track front subframe",
            factory,
            Some(wide),
        ));
    }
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

/// The slots a body panel of `chassis` has for what goes on it: the front lip on the
/// front bumper, a mirror on a (front) door, the spoiler on the lid, the diffuser under
/// the rear bumper.
fn panel_slots(car: &Car, panel: Panel) -> Vec<SlotDef> {
    let id = car.chassis.name.to_lowercase();
    let layout = car.layout;
    let (name, kind, part) = match panel {
        Panel::FrontBumper if layout.formula => ("Front wing", Panel::FrontLip, "front-lip"),
        _ if layout.formula => return Vec::new(),
        Panel::FrontBumper => ("Front lip", Panel::FrontLip, "front-lip"),
        Panel::Door => ("Mirror", Panel::Mirror, "mirror"),
        Panel::Hatch => (layout.spoiler, Panel::RearSpoiler, "rear-spoiler"),
        Panel::RearBumper => ("Diffuser", Panel::Diffuser, "diffuser"),
        _ => return Vec::new(),
    };
    vec![on(
        slot(name, Kind::Body(kind), false),
        &format!("{id}.{part}"),
    )]
}

/// The centre couplings the factory fits: id, name, the share of the torque to the front,
/// and how they move torque from the faster axle to the slower one. The reactive coupling
/// (stock on the AWD gearbox) is a clutch pack between the front and the rear: its
/// controller presses it with the pedal (floored, 40 % of the drive goes to the rear;
/// cruising, little), and it sends torque back the more the fronts spin faster than the
/// rears. The controlled coupling (the Shrike 3.7 TT's) is
/// pressed by the pedal as the reactive one but not by the axles' speeds, so lifting
/// off and braking it lets the axles go their own ways: the reactive one's pull between
/// them there braked a rear transaxle's driven rears with the fronts and spun the car
/// braking in a fast bend.
pub const CENTRES: [(&str, &str, f32, Differential); 2] = [
    (
        "centre.reactive",
        "Reactive centre coupling",
        1.0,
        Differential {
            coupling: 250.0,
            limit: 2500.0,
            preload: 0.4,
        },
    ),
    (
        "centre.controlled",
        "Controlled centre coupling",
        1.0,
        Differential {
            coupling: 0.0,
            limit: 2500.0,
            preload: 0.4,
        },
    ),
];
const CENTRE_MASS: f32 = 8.0;

/// How much further either way than the suspension kit's reach camber plates let the
/// front camber go (degrees): enough for the track kit's to stand the Harlow 5.0 Drift's
/// loaded outside front upright at opposite lock.
pub const PLATE_CAMBER: f32 = 2.5;

/// Sound deadening's mass (kg) per square metre of a shell's floor (its wheelbase times
/// its width) at the most insulation (`Chassis::insulation`).
const DEADENING_MASS: f32 = 12.0;

/// How much of the full sound deadening the light one is: what it weighs, and what it
/// keeps out of the cabin (`Does::Deadening`).
const LIGHT_DEADENING: f32 = 0.4;

/// What a road car's full sound deadening weighs (kg): more on a bigger shell, and on a quieter
/// one. The shells' masses are without it.
pub(super) fn deadening_mass(chassis: &Chassis) -> f32 {
    let floor = chassis.wheelbase * chassis.body.width;
    (DEADENING_MASS * floor * chassis.insulation * 10.0).round() / 10.0
}

/// Masses of the rear driveline's parts (kg): a plain rear subframe, one with a mount for a
/// differential (its housing), a prop shaft, a pair of rear drive shafts, a floor tunnel.
const SUBFRAME_MASS: f32 = 18.0;
const MOUNTED_SUBFRAME_MASS: f32 = 34.0;
const PROP_SHAFT_MASS: f32 = 14.0;
const DRIVE_SHAFTS_MASS: f32 = 12.0;
const TUNNEL_KIT_MASS: f32 = 8.0;

/// Whether one of `car`'s trims leaves the factory with all-wheel drive (`TrimSpec::awd`).
fn awd_trim(car: &Car) -> bool {
    car.trims.iter().any(|spec| spec.awd)
}

/// `chassis`' stock drive shafts and prop shaft, where its trims have them: front ones
/// where its gearbox sits across it or drives the front too (`<id>.drive-shafts`), rear
/// ones behind an inline gearbox, a transaxle or all-wheel drive (`<id>.rear-drive-shafts`),
/// a prop shaft behind an inline gearbox or with all-wheel drive (`<id>.prop-shaft`).
fn shaft_defs(car: &Car, gearboxes: &[Gearbox], add: &mut impl FnMut(Def)) {
    let chassis = &car.chassis;
    let id = chassis.name.to_lowercase();
    let stock = car.shafts;
    let kind = gearboxes[chassis.gearbox].kind;
    let awd = awd_trim(car) && chassis.tunnel != Tunnel::Never;
    if kind == GearboxKind::Transverse || (kind == GearboxKind::Transaxle && awd) {
        add(Def::new(
            &format!("{id}.drive-shafts"),
            "Front drive shafts",
            Kind::DriveShafts,
            Does::DriveShafts {
                torque: stock[FRONT_SHAFTS].round(),
            },
            [0.8, 0.3, 0.15],
            DRIVE_SHAFTS_MASS,
        )
        .on(&format!("{id}.drive-shafts"))
        .wears(Wear::Shaft));
    }
    if kind != GearboxKind::Transverse || awd {
        add(Def::new(
            &format!("{id}.rear-drive-shafts"),
            "Rear drive shafts",
            Kind::DriveShafts,
            Does::DriveShafts {
                torque: stock[REAR_SHAFTS].round(),
            },
            [0.8, 0.3, 0.15],
            DRIVE_SHAFTS_MASS,
        )
        .on(&format!("{id}.rear-drive-shafts"))
        .wears(Wear::Shaft));
    }
    if chassis.tunnel != Tunnel::Never && (kind == GearboxKind::Inline || awd) {
        add(Def::new(
            &format!("{id}.prop-shaft"),
            "Prop shaft",
            Kind::PropShaft,
            Does::PropShaft {
                torque: stock[PROP_SHAFT].round(),
            },
            [1.8, 0.15, 0.15],
            PROP_SHAFT_MASS,
        )
        .on(&format!("{id}.prop-shaft"))
        .needs(TUNNEL)
        .wears(Wear::Shaft));
    }
}

/// `chassis`' rear driveline parts: its factory rear subframe (`<id>.rear-subframe`: with a
/// mount for a differential if its factory gearbox (in `gearboxes`) is inline, with only
/// the rear drive shafts behind a transaxle, else plain), and where its trims have them a
/// rear subframe with a mount for all-wheel drive (`<id>.rear-subframe.awd`, made for its
/// pickup points), a wide-track one (`<id>.rear-subframe.wide`, `Car::wide`: with a mount
/// unless behind a transaxle), and the floor tunnel welded in for all-wheel drive where the
/// shell takes one as a kit.
fn rear_defs(car: &Car, gearboxes: &[Gearbox], add: &mut impl FnMut(Def)) {
    let chassis = &car.chassis;
    let name = &chassis.name;
    let id = name.to_lowercase();
    let mounted = gearboxes[chassis.gearbox].kind == GearboxKind::Inline;
    let transaxle = gearboxes[chassis.gearbox].kind == GearboxKind::Transaxle;
    let subframe = |part: String, title: &str, mount: bool, wide: Option<Wide>| {
        let mut def = Def::new(
            &part,
            title,
            Kind::RearSubframe,
            Does::RearSubframe {
                mount,
                linkage: wide.map_or(car.linkages[1], |wide| wide.rear),
                wider: wide.map_or(0.0, |wide| wide.track[1]),
            },
            [1.3, 0.7, 0.35],
            match wide {
                Some(wide) => wide.mass[1],
                None if mount => MOUNTED_SUBFRAME_MASS,
                None => SUBFRAME_MASS,
            },
        )
        .on(&format!("{id}.rear-subframe"));
        let shafts = on(
            slot("Rear drive shafts", Kind::DriveShafts, false),
            &format!("{id}.rear-drive-shafts"),
        );
        if mount {
            def = def.slots(vec![
                slot("Rear differential", Kind::Differential, false),
                shafts,
            ]);
        } else if transaxle {
            // The transaxle's differential drives the rear wheels through these.
            def = def.slots(vec![shafts]);
        }
        def
    };
    let title = if mounted {
        "Rear subframe with a differential mount"
    } else {
        "Rear subframe"
    };
    add(subframe(
        format!("{id}.rear-subframe"),
        title,
        mounted,
        None,
    ));
    // Behind a transaxle the wide one carries only the drive shafts, as the plain one.
    if car.wide.is_some() && transaxle {
        add(subframe(
            format!("{id}.rear-subframe.wide"),
            "Wide-track rear subframe",
            false,
            car.wide,
        ));
    }
    if chassis.tunnel == Tunnel::Never {
        return;
    }
    if !mounted && !transaxle && car.trims.iter().any(|spec| spec.awd && !spec.wide) {
        add(subframe(
            format!("{id}.rear-subframe.awd"),
            "Rear subframe with a differential mount",
            true,
            None,
        ));
    }
    if car.wide.is_some() && !transaxle {
        add(subframe(
            format!("{id}.rear-subframe.wide"),
            "Wide-track rear subframe with a differential mount",
            true,
            car.wide,
        ));
    }
    if chassis.tunnel == Tunnel::Kit && awd_trim(car) {
        add(Def::new(
            &format!("{id}.tunnel"),
            "Floor tunnel",
            Kind::Tunnel,
            Does::Tunnel,
            [1.6, 0.4, 0.25],
            TUNNEL_KIT_MASS,
        )
        .on(&format!("{id}.tunnel"))
        .provides(TUNNEL));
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

/// What a road car's body part `part` (its id after the chassis') does to the air: the
/// stock pieces nothing (the chassis' drag is with them), a roof spoiler a little
/// downforce at the back.
fn body_aero(part: &str) -> Aero {
    match part {
        "rear-spoiler" => Aero {
            drag: 0.006,
            downforce: [0.0, 0.03],
            ground: 0.0,
            wing: false,
        },
        _ => Aero::default(),
    }
}

/// A formula car's body parts (see `Layout::formula`): the nose with the front wing on it,
/// the engine cover, mirrors, the rear wing and the diffuser
/// (the shaped floor's), their numbers at the wings' `WING_REFERENCE` angle: about 2.8 m²
/// of downforce area at the factory angle, under a third of it at the front, against
/// ~0.9 m² of drag area with the chassis'. The floor's share grows nearer the ground
/// (`ground`). The downforce's balance sits behind the weight's, so the car grows more
/// stable as the air takes over (see "Skerry").
fn formula_body(id: &str, car: &Car, add: &mut impl FnMut(Def)) {
    let aero = |drag, downforce, ground, wing| Aero {
        drag,
        downforce,
        ground,
        wing,
    };
    let parts = [
        (
            "front-bumper",
            "Nose",
            Panel::FrontBumper,
            [1.0, 0.4, 0.35],
            6.0,
            Aero::default(),
        ),
        (
            "front-lip",
            "Front wing",
            Panel::FrontLip,
            [1.4, 0.5, 0.25],
            6.0,
            aero(0.12, [0.9, 0.0], 0.0, true),
        ),
        (
            "bonnet",
            "Engine cover",
            Panel::Bonnet,
            [1.6, 0.8, 0.5],
            8.0,
            Aero::default(),
        ),
        (
            "mirror",
            "Mirror",
            Panel::Mirror,
            [0.2, 0.1, 0.1],
            0.5,
            Aero::default(),
        ),
        (
            "rear-spoiler",
            "Rear wing",
            Panel::RearSpoiler,
            [1.0, 0.5, 0.6],
            7.0,
            aero(0.3, [0.0, 1.85], 0.0, true),
        ),
        (
            "diffuser",
            "Diffuser",
            Panel::Diffuser,
            [1.0, 0.9, 0.2],
            5.0,
            aero(-0.02, [0.24, 0.64], 0.04, false),
        ),
    ];
    for (part, title, panel, size, mass, aero) in parts {
        let mut def = Def::new(
            &format!("{id}.{part}"),
            title,
            Kind::Body(panel),
            Does::Body(aero),
            size,
            mass,
        )
        .on(&format!("{id}.{part}"))
        .slots(panel_slots(car, panel))
        .painted();
        if aero.wing {
            def = def.knobs(wing_knobs());
        }
        add(def);
    }
}

/// What the factory fits of the catalogue's lists that parts are made from: the engine
/// parts (`(slot, part)` in the catalogue's `slots`) and exhaust manifolds (`(family,
/// manifold)`) of every version's preset and the trims' own (`TrimSpec::fitted`), and the
/// gearboxes of the chassis and their trims. Only these are made as parts: the lists'
/// other entries are the engine model's and the simulation's, for parts to come.
/// `all`: everything counts as fitted, for tests (`with_every_item`).
struct Factory {
    parts: Vec<(usize, usize)>,
    manifolds: Vec<(usize, usize)>,
    gearboxes: Vec<usize>,
    all: bool,
}

impl Factory {
    fn of(catalogue: &Catalogue, cars: &[Car], all: bool) -> Self {
        let mut parts = Vec::new();
        let mut manifolds = Vec::new();
        for (f, family) in catalogue.families.iter().enumerate() {
            for version in &family.versions {
                parts.extend(version.preset.chosen.iter().copied().enumerate());
                manifolds.push((f, version.preset.manifold));
            }
        }
        let mut gearboxes = Vec::new();
        for car in cars {
            gearboxes.push(car.chassis.gearbox);
            for spec in &car.trims {
                for &(slot, part) in spec.fitted {
                    let s = (catalogue.slots.iter()).position(|kind| kind.role == slot);
                    let p = s.and_then(|s| {
                        (catalogue.slots[s].parts.iter()).position(|made| made.name == part)
                    });
                    parts.extend(s.zip(p));
                }
                let gearbox = spec.gearbox.and_then(|name| {
                    (catalogue.gearboxes.iter()).position(|gearbox| gearbox.name == name)
                });
                gearboxes.extend(gearbox);
            }
        }
        Self {
            parts,
            manifolds,
            gearboxes,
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

    /// Whether the factory fits the catalogue's gearbox `gearbox`.
    fn fits_gearbox(&self, gearbox: usize) -> bool {
        self.all || self.gearboxes.contains(&gearbox)
    }
}

/// Every part there is: the factory's (what the trims and factory engines are built of,
/// with engine mounts for swaps between the factory engines), and the universal sensors,
/// gauges and the laptop.
fn defs(catalogue: &Catalogue, cars: &[Car], contents: &Contents, all: bool) -> Vec<PartDef> {
    let factory = Factory::of(catalogue, cars, all);
    let mut defs = Vec::new();
    let mut add = |def: Def| defs.push(def.done());
    for (c, car) in cars.iter().enumerate() {
        let chassis = &car.chassis;
        let name = &chassis.name;
        let id = name.to_lowercase();
        let body = &chassis.body;
        let shell = [body.length, body.width, 1.4];
        let mut shell = Def::new(
            &id,
            name,
            Kind::Chassis,
            Does::Chassis(c),
            shell,
            chassis.mass,
        )
        .painted()
        .knobs(chassis_knobs())
        .slots(chassis_slots(catalogue, car));
        if chassis.tunnel == Tunnel::Factory {
            shell = shell.provides(TUNNEL);
        }
        shell.maker = (catalogue.makers.iter()).position(|maker| maker.id == car.maker);
        add(shell);
        front_defs(catalogue, car, &mut add);
        rear_defs(car, &catalogue.gearboxes, &mut add);
        shaft_defs(car, &catalogue.gearboxes, &mut add);
        let layout = car.layout;
        let panels = [
            (
                "front-bumper",
                "Front bumper",
                Panel::FrontBumper,
                [1.7, 0.4, 0.4],
                6.0,
            ),
            ("bonnet", "Bonnet", Panel::Bonnet, [1.2, 1.4, 0.1], 12.0),
            ("fender", "Fender", Panel::Fender, [1.0, 0.3, 0.7], 4.0),
            ("door", "Door", Panel::Door, [1.3, 0.2, 1.1], 20.0),
            (
                "rear-door",
                "Rear door",
                Panel::RearDoor,
                [1.0, 0.2, 1.1],
                16.0,
            ),
            ("mirror", "Mirror", Panel::Mirror, [0.25, 0.15, 0.15], 1.0),
            ("hatch", layout.lid, Panel::Hatch, [1.3, 1.0, 0.25], 15.0),
            (
                "rear-spoiler",
                layout.spoiler,
                Panel::RearSpoiler,
                [1.1, 0.3, 0.1],
                2.0,
            ),
            (
                "rear-bumper",
                "Rear bumper",
                Panel::RearBumper,
                [1.7, 0.4, 0.4],
                6.0,
            ),
        ];
        if layout.formula {
            formula_body(&id, car, &mut add);
        } else {
            for (part, title, panel, size, mass) in panels {
                let made = match panel {
                    Panel::RearDoor => layout.rear_doors,
                    Panel::RearSpoiler => car.trims.iter().any(|spec| spec.spoiler),
                    _ => true,
                };
                if !made {
                    continue;
                }
                let def = Def::new(
                    &format!("{id}.{part}"),
                    title,
                    Kind::Body(panel),
                    Does::Body(body_aero(part)),
                    size,
                    mass,
                );
                add(def
                    .on(&format!("{id}.{part}"))
                    .slots(panel_slots(car, panel))
                    .painted());
            }
            // The full lining, and a light one (less of it, for less weight) where a trim
            // has it.
            let light = factory.all || car.trims.iter().any(|spec| spec.light_deadening);
            for (part, title, share) in [
                ("sound-deadening", "Sound deadening", 1.0),
                (
                    "sound-deadening.light",
                    "Light sound deadening",
                    LIGHT_DEADENING,
                ),
            ] {
                if share < 1.0 && !light {
                    continue;
                }
                add(Def::new(
                    &format!("{id}.{part}"),
                    title,
                    Kind::Deadening,
                    Does::Deadening(share),
                    [1.2, 0.6, 0.4],
                    (deadening_mass(chassis) * share * 10.0).round() / 10.0,
                )
                .on(&format!("{id}.sound-deadening")));
            }
            // Where a trim is wide: widebody fenders, and rear flares to weld on, with room
            // for the tires its wide-track subframes need.
            if let Some(wide) = car.wide {
                add(Def::new(
                    &format!("{id}.fender.wide"),
                    "Widebody fender",
                    Kind::Body(Panel::Fender),
                    Does::Arch { wider: wide.arches },
                    [1.1, 0.4, 0.75],
                    5.0,
                )
                .on(&format!("{id}.fender"))
                .painted());
                add(Def::new(
                    &format!("{id}.flares.rear"),
                    "Rear flares",
                    Kind::Flares,
                    Does::Arch { wider: wide.arches },
                    [1.0, 0.5, 0.6],
                    6.0,
                )
                .on(&format!("{id}.flares.rear"))
                .painted());
            }
            // A tall rear wing in the rear spoiler's place, its angle set at alignment shops,
            // where a trim has it.
            if car.trims.iter().any(|spec| spec.wing) {
                add(Def::new(
                    &format!("{id}.wing"),
                    "Rear wing",
                    Kind::Body(Panel::RearSpoiler),
                    Does::Body(Aero {
                        drag: 0.05,
                        downforce: [0.0, 0.32],
                        ground: 0.0,
                        wing: true,
                    }),
                    [1.4, 0.45, 0.35],
                    6.0,
                )
                .on(&format!("{id}.rear-spoiler"))
                .painted()
                .knobs(wing_knobs()));
            }
        }
        // The brakes its trims have.
        for &(part, title, mass, brake) in &car.brakes {
            if !factory.all && !car.trims.iter().any(|spec| spec.brakes.contains(&part)) {
                continue;
            }
            let def = Def::new(
                &format!("{id}.brake.{part}"),
                title,
                Kind::Brake,
                Does::Brake(brake),
                [0.35, 0.35, 0.2],
                mass,
            );
            add(def.on(&format!("{id}.hub")).wears(Wear::Pads));
        }
        for (axle, end) in ["front", "rear"].into_iter().enumerate() {
            add(Def::new(
                &format!("{id}.anti-roll-bar.{end}"),
                &format!("{} anti-roll bar", if axle == 0 { "Front" } else { "Rear" }),
                Kind::AntiRollBar,
                Does::AntiRollBar(axle),
                [1.3, 0.3, 0.15],
                3.0,
            )
            .on(&format!("{id}.anti-roll-bar.{end}")));
        }
        for (kit, suspension) in catalogue.suspensions.iter().enumerate() {
            // A formula car leaves the factory on race springs: no kits to fit, but its
            // ride height is set (the floor's downforce against it scraping).
            if layout.formula && kit > 0 {
                continue;
            }
            // The kits its trims leave the factory on.
            if !factory.all && !car.trims.iter().any(|spec| spec.suspension == kit) {
                continue;
            }
            let s = slug(&suspension.name);
            // Stock springs sit where they sit; the sport kit's perches lower the body,
            // the track kit's coilovers more.
            let knobs = match kit {
                0 if layout.formula => spring_knobs(-20.0, 30.0, 0.0),
                0 => Vec::new(),
                1 => spring_knobs(-40.0, 0.0, -25.0),
                _ => spring_knobs(-70.0, 10.0, -40.0),
            };
            add(Def::new(
                &format!("{id}.spring.{s}"),
                &format!("{} spring", suspension.name),
                Kind::Spring,
                Does::Spring(kit),
                [0.3, 0.15, 0.15],
                2.0,
            )
            .on(&format!("{id}.spring"))
            .knobs(knobs));
            add(Def::new(
                &format!("{id}.damper.{s}"),
                &format!("{} damper", suspension.name),
                Kind::Damper,
                Does::Damper(kit),
                [0.6, 0.12, 0.12],
                3.0,
            )
            .on(&format!("{id}.damper"))
            .knobs(damper_knobs(suspension.adjustable)));
        }
    }
    add(Def::new(
        "seat.stock",
        "Stock seat",
        Kind::Seat(Seat::Front),
        Does::Nothing,
        [0.6, 0.55, 1.0],
        16.0,
    ));
    // Steering knuckles, for any car: the standard one gives the chassis' lock and
    // Ackermann; the modified one (the Harlow 5.0 Drift's) has a steering arm shorter (the tie rod's pickup nearer
    // the steering axis), so the same rack travel turns the wheel half as far again: more
    // lock for drifting, and a quicker ratio. Its arm also points straight back, as drift
    // knuckles' do, so the wheels steer parallel: no Ackermann (sliding, both front wheels
    // go much the same way, and Ackermann's toe-out at that much lock has them fight).
    add(Def::new(
        "knuckle.standard",
        "Standard knuckle",
        Kind::Knuckle,
        Does::Knuckle {
            lock: 1.0,
            ackermann: 1.0,
        },
        [0.35, 0.25, 0.2],
        3.0,
    ));
    add(Def::new(
        "knuckle.modified",
        "Modified knuckle",
        Kind::Knuckle,
        Does::Knuckle {
            lock: 1.5,
            ackermann: 0.0,
        },
        [0.35, 0.25, 0.2],
        3.5,
    ));
    // Suspension bushings, for any road car, the whole set: the factory's rubber gives as
    // the chassis says (`Chassis::compliance_steer` and the rest). Their mass is in the
    // arms'.
    add(Def::new(
        "bushings.rubber",
        "Rubber bushings",
        Kind::Bushings,
        Does::Bushings(1.0),
        [0.4, 0.3, 0.2],
        0.0,
    ));
    // Camber and caster plates (the Harlow 5.0 Drift's), for a road car's front: slotted
    // top mounts in place of
    // the rubber ones, as heavy (their mass is in the arms'). The camber goes further
    // than the kit's reach and the caster can be set (`plate_knobs`).
    add(Def::new(
        "plates.camber-caster",
        "Camber and caster plates",
        Kind::Plates,
        Does::Plates(PLATE_CAMBER),
        [0.3, 0.1, 0.15],
        0.0,
    )
    .knobs(plate_knobs()));
    add(Def::new(
        "seat.bucket",
        "Bucket seat",
        Kind::Seat(Seat::Front),
        Does::Nothing,
        [0.6, 0.5, 1.0],
        6.0,
    ));
    add(Def::new(
        "rear-bench.stock",
        "Stock rear bench",
        Kind::Seat(Seat::RearBench),
        Does::Nothing,
        [1.3, 0.6, 0.9],
        18.0,
    ));
    // Gadgets (see `gadget_slots`): sensors, gauges and the tuning laptop.
    for (id, name, gadget, size, mass) in [
        (
            "tire-sensor.infrared",
            "Infrared tire temperature sensor",
            Gadget::TireSensor,
            [0.06, 0.04, 0.04],
            0.1,
        ),
        (
            "gauge.tire-temperature",
            "Tire temperature gauge",
            Gadget::TireGauge,
            [0.1, 0.1, 0.08],
            0.3,
        ),
        (
            "gauge.lambda",
            "Wideband lambda gauge",
            Gadget::LambdaGauge,
            [0.06, 0.06, 0.08],
            0.2,
        ),
        (
            "gauge.knock-light",
            "Knock light",
            Gadget::KnockLight,
            [0.05, 0.03, 0.03],
            0.1,
        ),
        (
            "laptop.tuning",
            "Tuning laptop",
            Gadget::Laptop,
            [0.35, 0.25, 0.03],
            2.5,
        ),
        (
            "gauge.boost",
            "Boost gauge",
            Gadget::BoostGauge,
            [0.06, 0.06, 0.08],
            0.2,
        ),
        (
            "gauge.egt",
            "EGT gauge",
            Gadget::EgtGauge,
            [0.06, 0.06, 0.08],
            0.2,
        ),
    ] {
        add(Def::new(
            id,
            name,
            Kind::Gadget(gadget),
            Does::Nothing,
            size,
            mass,
        ));
    }
    // Horns (see `Horn`), the kinds the cars come with: any fits any road car's horn slot.
    for (horn, name, size, mass) in [
        (Horn::Single, "Single-tone horn", [0.1, 0.1, 0.06], 0.4),
        (Horn::Dual, "Dual-tone horn", [0.22, 0.1, 0.06], 0.8),
        (Horn::LowDual, "Low dual-tone horn", [0.3, 0.16, 0.12], 1.2),
        (Horn::Classic, "Classic horn", [0.18, 0.12, 0.12], 1.5),
        (Horn::Air, "Air horn", [0.5, 0.2, 0.15], 3.5),
    ] {
        if !cars
            .iter()
            .any(|car| car.horn == horn && !car.layout.formula)
        {
            continue;
        }
        add(Def::new(
            &format!("horn.{}", horn.slug()),
            name,
            Kind::Horn,
            Does::Horn(horn),
            size,
            mass,
        ));
    }
    // Instrument clusters (see `cluster`): a part for each design and scales the trims
    // have; any fits any car's slot. Weighing nothing (in the dashboard's mass).
    let shared: Shared = Arc::new(catalogue.clone());
    let mut clusters = Vec::new();
    for car in cars {
        for spec in &car.trims {
            let (id, cluster) = factory_cluster(&shared, car, spec);
            if clusters.contains(&id) {
                continue;
            }
            let name = format!(
                "{}, {} km/h, {} rpm (red from {})",
                car.cluster.name,
                cluster.speedo,
                crate::cluster::thousands(cluster.revs),
                crate::cluster::thousands(cluster.red)
            );
            add(Def::new(
                &id,
                &name,
                Kind::Cluster,
                Does::Cluster(cluster),
                [0.32, 0.16, 0.12],
                0.0,
            ));
            clusters.push(id);
        }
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
    for (g, gearbox) in catalogue.gearboxes.iter().enumerate() {
        if !factory.fits_gearbox(g) {
            continue;
        }
        // Made for the chassis whose layout takes it (transverse, inline…). The formula
        // car's H-pattern box has an id of its own, not its name's: saved cars hold it,
        // and a definition whose id changes takes its item out of them (`saved.rs`), so
        // it must stay.
        let id = match gearbox.name.as_str() {
            "K 6-speed close-ratio (transaxle)" => "k-6-speed-sequential-transaxle".to_string(),
            name => slug(name),
        };
        let def = Def::new(
            &format!("gearbox.{id}"),
            &gearbox.name,
            Kind::Gearbox,
            Does::Gearbox(g),
            [0.6, 0.45, 0.4],
            gearbox.mass,
        )
        .wears(Wear::Gears);
        // Its differential, unless it's inline (then the differential is at the rear
        // axle, in the rear subframe), and a centre coupling with a transfer output.
        let mut slots = vec![slot("Final drive", Kind::FinalDrive, true)];
        if gearbox.kind != GearboxKind::Inline {
            let differential = slot("Differential", Kind::Differential, true);
            slots.push(stocked(differential, "differential.open"));
        }
        if gearbox.transfer {
            let coupling = slot("Centre coupling", Kind::Centre, false);
            slots.push(stocked(coupling, "centre.reactive"));
        }
        // A transverse gearbox on its engine's bellhousing (it stays with its engine
        // family: they don't all turn the same way), the others on the shell.
        let mount = match gearbox.kind {
            GearboxKind::Transverse => bellhousing_mount(&gearbox.bellhousing),
            kind => gearbox_mount(kind),
        };
        add(def.slots(slots).on(&mount));
    }
    add(Def::new(
        "final-drive",
        "Final drive",
        Kind::FinalDrive,
        Does::FinalDrive,
        [0.25, 0.25, 0.1],
        3.0,
    )
    .knobs(vec![knob("Ratio", 2.0, 6.0, 4.4)]));
    for (limited_slip, id, title) in [
        (false, "differential.open", "Open differential"),
        (
            true,
            "differential.limited-slip",
            "Limited-slip differential",
        ),
    ] {
        add(Def::new(
            id,
            title,
            Kind::Differential,
            Does::Differential { limited_slip },
            [0.3, 0.3, 0.25],
            6.0,
        ));
    }
    // Centre couplings (the reactive one is the AWD gearboxes' stock one).
    for (id, title, front, coupling) in CENTRES {
        add(Def::new(
            id,
            title,
            Kind::Centre,
            Does::Centre { front, coupling },
            [0.3, 0.25, 0.25],
            CENTRE_MASS,
        ));
    }
    // The stock clutch (every trim's).
    for (k, clutch) in catalogue.clutches.iter().enumerate() {
        if k > 0 && !factory.all {
            continue;
        }
        add(Def::new(
            &format!("clutch.{}", slug(&clutch.name)),
            &format!("{} clutch", clutch.name),
            Kind::Clutch,
            Does::Clutch(k),
            [0.3, 0.3, 0.08],
            5.0,
        )
        .wears(Wear::Clutch));
    }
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
            // The turbos and superchargers keep their parts' old ids (saved cars have
            // them), from when they shared a slot.
            let prefix = match kind.name.as_str() {
                super::TURBO_SLOT | super::SUPERCHARGER_SLOT => "turbocharger".to_string(),
                name => slug(name),
            };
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
                &format!("{prefix}.{}", slug(&part.name)),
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

/// A brake part: its id after the chassis' "<id>.brake.", its name, mass (kg) and brake.
pub(super) type BrakeDef = (&'static str, &'static str, f32, Brake);

/// A brake of this torque (N·m), smallest rim, heat capacity (J/K), cooling standing and
/// per m/s (W/K), fade temperature (K) and pads' life (MJ).
pub(super) fn brake(
    torque: f32,
    min_rim: u8,
    heat: f32,
    cooling: [f32; 2],
    fade: f32,
    life: f32,
) -> Brake {
    Brake {
        torque,
        min_rim,
        heat,
        cooling,
        fade,
        life,
    }
}

/// The hatch's brakes (`hatch`) made for a heavier car on bigger wheels: torque, heat
/// capacity, cooling and the pads' life `scale` times theirs, behind rims of `rim` inches
/// and more (the big kit and the large vented disc an inch more, the rear ones an inch
/// less); no solid disc, and a
/// large vented front disc (a hot trim's) between the vented one and the big kit.
pub(super) fn scaled_brakes(hatch: &[BrakeDef], scale: f32, rim: u8) -> Vec<BrakeDef> {
    let mut brakes = Vec::new();
    for &(part, title, mass, brake) in hatch {
        if part == "front-solid" {
            continue;
        }
        let bigger = part == "front-big";
        let made = |brake: Brake, bigger: bool| Brake {
            torque: (brake.torque * scale / 10.0).round() * 10.0,
            min_rim: match (bigger, part.starts_with("rear")) {
                (true, _) => rim + 1,
                (_, true) => rim - 1,
                _ => rim,
            },
            heat: (brake.heat * scale / 100.0).round() * 100.0,
            cooling: brake.cooling.map(|c| (c * scale * 10.0).round() / 10.0),
            life: (brake.life * scale / 10.0).round() * 10.0,
            ..brake
        };
        let mass = (mass * scale.sqrt()).round();
        if part == "front-big" {
            // Between the vented disc and the big kit.
            let vented = hatch
                .iter()
                .find(|b| b.0 == "front-vented")
                .expect("vented");
            let large = Brake {
                torque: 0.5 * (vented.3.torque + brake.torque),
                heat: 0.5 * (vented.3.heat + brake.heat),
                fade: 0.5 * (vented.3.fade + brake.fade),
                life: 0.5 * (vented.3.life + brake.life),
                ..brake
            };
            brakes.push((
                "front-vented-large",
                "Large vented front disc brake",
                mass - 1.0,
                made(large, true),
            ));
        }
        brakes.push((part, title, mass, made(brake, bigger)));
    }
    brakes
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

/// What sets a stock car apart: its factory engine, wheels (front and rear), rims,
/// brakes (front and rear, by the part ids after the chassis' "<id>.brake."),
/// differential, whether it has a rear spoiler, and its gearbox (by name) and final drive
/// where they aren't the chassis'.
#[derive(Clone)]
pub(super) struct TrimSpec {
    pub(super) engine: String,
    /// The chassis' stock car with its engine (`Trim::stock`): each engine of a chassis has
    /// one, its others (an automatic, all-wheel drive) say `false`.
    pub(super) stock: bool,
    pub(super) name: String,
    pub(super) wheels: [Wheel; 2],
    pub(super) rim: &'static str,
    pub(super) brakes: [&'static str; 2],
    pub(super) limited_slip: bool,
    pub(super) spoiler: bool,
    pub(super) gearbox: Option<&'static str>,
    pub(super) final_drive: Option<f32>,
    /// All-wheel drive: the rear subframe with a differential mount (an open
    /// differential), a prop shaft (along the floor tunnel, welded in where the shell
    /// takes one as a kit), and the gearbox's stock centre coupling.
    pub(super) awd: bool,
    /// The centre coupling its all-wheel-drive gearbox leaves the factory with (a
    /// `CENTRES` id), where it isn't the gearbox's stock one.
    pub(super) centre: Option<&'static str>,
    /// Wide from the factory: the wide-track subframes front and rear (`Car::wide`; the
    /// rear one's mount with an open differential and the drive shafts), widebody
    /// fenders, and the rear flares welded on.
    pub(super) wide: bool,
    /// The trim's id after the chassis' ("<id>."), where it isn't its name's slug.
    pub(super) id: Option<&'static str>,
    /// The suspension kit it leaves the factory on (in `suspensions`), aligned and set
    /// to the kit's ride height as it comes.
    pub(super) suspension: usize,
    /// Engine parts the factory fits in place of the version's own, as (slot's role, part's
    /// name) in the catalogue's `slots` (the car's exhaust, say).
    pub(super) fitted: &'static [(&'static str, &'static str)],
    /// It leaves the factory with the light sound deadening in place of the full one.
    pub(super) light_deadening: bool,
    /// It leaves the factory with the rear wing on its lid (in the spoiler's place, at its
    /// knob's factory angle), no splitter: on a rear-engined car the splitter's downforce,
    /// growing as the nose dips lifting off, spun it at speed.
    pub(super) wing: bool,
    /// The steering knuckles it leaves the factory with (a knuckle's id).
    pub(super) knuckle: &'static str,
    /// It leaves the factory with bucket seats in front.
    pub(super) bucket_seats: bool,
    /// Its camber front and rear (degrees) where it isn't the suspension kit's as aligned
    /// (past the kit's reach at the front only with `plates`).
    pub(super) camber: Option<[f32; 2]>,
    /// It leaves the factory with camber and caster plates, the caster this far from the
    /// chassis' (degrees).
    pub(super) plates: Option<f32>,
    /// Its speedometer's top (km/h; `speedo`): the first 20 km/h at or above its top
    /// speed (`factory_clusters_read_their_trims`).
    pub(super) speedo: u16,
}

impl TrimSpec {
    /// A trim of `engine` called `name` on `wheels` (both axles) of `rim`, with `brakes`,
    /// an open differential, no spoiler, and the chassis' gearbox and final drive.
    pub(super) fn new(
        engine: &str,
        name: &str,
        wheel: Wheel,
        rim: &'static str,
        brakes: [&'static str; 2],
    ) -> Self {
        Self {
            engine: engine.into(),
            stock: true,
            name: name.into(),
            wheels: [wheel; 2],
            rim,
            brakes,
            limited_slip: false,
            spoiler: false,
            gearbox: None,
            final_drive: None,
            awd: false,
            centre: None,
            wide: false,
            id: None,
            suspension: 0,
            fitted: &[],
            light_deadening: false,
            wing: false,
            knuckle: "knuckle.standard",
            bucket_seats: false,
            camber: None,
            plates: None,
            speedo: 0,
        }
    }

    /// With its speedometer to `kmh`.
    pub(super) fn speedo(self, kmh: u16) -> Self {
        Self {
            speedo: kmh,
            ..self
        }
    }
}

/// The instrument cluster trim `spec` of `car` leaves the factory with, and its part's id
/// (`cluster.<design>.<speedo>-<revs>-<red>`): its design, its speedometer to the trim's
/// `speedo`, its rev counter's scale and red band from the factory engine's redline.
fn factory_cluster(catalogue: &Shared, car: &Car, spec: &TrimSpec) -> (String, Cluster) {
    assert!(
        spec.speedo > 0,
        "{} {}: no speedometer's top",
        car.chassis.name,
        spec.name
    );
    let redline = Parts::factory_in(catalogue, &spec.engine)
        .expect("a factory engine")
        .hardware()
        .redline();
    let cluster = Cluster {
        speedo: spec.speedo,
        revs: crate::cluster::rev_top(redline),
        red: crate::cluster::red_from(redline),
        look: Look::Dials(car.cluster.dials.clone()),
    };
    let id = format!(
        "cluster.{}.{}-{}-{}",
        car.cluster.slug, cluster.speedo, cluster.revs, cluster.red
    );
    (id, cluster)
}

/// The rear subframe `chassis` leaves the factory with (`<chassis>.rear-subframe`), with
/// what goes into its mount if it has one (`differential`, else an open one, and the
/// drive shafts), and the factory's prop shaft to it if it has a mount.
fn factory_rear(
    catalogue: &Catalogue,
    chassis: usize,
    differential: Option<Item>,
) -> Option<(Item, Option<Item>)> {
    let id = catalogue.chassis.get(chassis)?.name.to_lowercase();
    let subframe = rear_subframe(catalogue, &format!("{id}.rear-subframe"), differential)?;
    let mounted = matches!(
        subframe.def(catalogue).does,
        Does::RearSubframe { mount: true, .. }
    );
    let prop = mounted
        .then(|| crate::items::by_id(catalogue, &format!("{id}.prop-shaft")))
        .flatten()
        .map(|def| Item::new(catalogue, def, 0));
    Some((subframe, prop))
}

/// A new rear subframe of definition `id`, its mount (if it has one) filled with
/// `differential` (else an open one) and the chassis' drive shafts.
fn rear_subframe(catalogue: &Catalogue, id: &str, differential: Option<Item>) -> Option<Item> {
    let def = crate::items::by_id(catalogue, id)?;
    let mut subframe = Item::new(catalogue, def, 0);
    let chassis = id.split('.').next().unwrap_or_default();
    let slots = catalogue.defs[def].slots.clone();
    let mut differential = differential;
    for (slot, place) in slots.iter().zip(&mut subframe.slots) {
        *place = match slot.kind {
            Kind::Differential => Some(differential.take().or_else(|| {
                crate::items::by_id(catalogue, "differential.open")
                    .map(|d| Item::new(catalogue, d, 0))
            })?),
            Kind::DriveShafts => Some(Item::new(
                catalogue,
                crate::items::by_id(catalogue, &format!("{chassis}.rear-drive-shafts"))?,
                0,
            )),
            _ => None,
        };
    }
    Some(subframe)
}

/// The stock cars of every chassis (see `Car::trims`).
fn trims(catalogue: &Shared, cars: &[Car]) -> Vec<Trim> {
    let def = |id: &str| {
        (catalogue.defs.iter())
            .position(|def| def.id == id)
            .unwrap_or_else(|| panic!("no part {id}"))
    };
    let mut trims = Vec::new();
    for (c, model) in cars.iter().enumerate() {
        let chassis = &model.chassis;
        let id = chassis.name.to_lowercase();
        for spec in &model.trims {
            let mut car = Item::new(catalogue, def(&id), chassis.paint);
            let made = |part: &str| Item::new(catalogue, def(part), chassis.paint);
            let slots = catalogue.defs[car.def].slots.clone();
            let formula = model.layout.formula;
            let transaxle = catalogue.gearboxes[chassis.gearbox].kind == GearboxKind::Transaxle;
            for (slot, item) in slots.iter().zip(&mut car.slots) {
                let part = match slot.kind {
                    // A formula car's nose with its front wing.
                    Kind::Body(Panel::FrontBumper) if formula => {
                        let mut nose = made(&format!("{id}.front-bumper"));
                        nose.slots[0] = Some(made(&format!("{id}.front-lip")));
                        *item = Some(nose);
                        continue;
                    }
                    Kind::Body(Panel::FrontBumper) => format!("{id}.front-bumper"),
                    Kind::Body(Panel::Bonnet) => format!("{id}.bonnet"),
                    Kind::Body(Panel::Fender) if spec.wide => format!("{id}.fender.wide"),
                    Kind::Body(Panel::Fender) => format!("{id}.fender"),
                    // Welded in at the factory: the rear flares of a wide trim, and the
                    // floor tunnel (where the shell has none) for a prop shaft.
                    Kind::Flares if spec.wide => format!("{id}.flares.rear"),
                    Kind::Tunnel if spec.awd => format!("{id}.tunnel"),
                    Kind::Body(Panel::Door) => {
                        // With its mirror.
                        let mut door = made(&format!("{id}.door"));
                        door.slots[0] = Some(made(&format!("{id}.mirror")));
                        *item = Some(door);
                        continue;
                    }
                    Kind::Body(Panel::RearDoor) => format!("{id}.rear-door"),
                    Kind::Body(Panel::Hatch) => {
                        // With its spoiler or its wing, if the trim has one.
                        let mut lid = made(&format!("{id}.hatch"));
                        lid.slots[0] = if spec.wing {
                            Some(made(&format!("{id}.wing")))
                        } else {
                            spec.spoiler.then(|| made(&format!("{id}.rear-spoiler")))
                        };
                        *item = Some(lid);
                        continue;
                    }
                    Kind::Body(Panel::RearBumper) => format!("{id}.rear-bumper"),
                    // On a formula car's shell (a road car's skirts are add-ons).
                    Kind::Body(Panel::Mirror) if formula => format!("{id}.mirror"),
                    Kind::Body(Panel::RearSpoiler) if formula => format!("{id}.rear-spoiler"),
                    Kind::Body(Panel::Diffuser) if formula => format!("{id}.diffuser"),
                    Kind::Seat(Seat::Front) if spec.bucket_seats => "seat.bucket".into(),
                    Kind::Seat(Seat::Front) => "seat.stock".into(),
                    Kind::Seat(Seat::RearBench) => "rear-bench.stock".into(),
                    // A rear transaxle's front shafts and differential only with
                    // all-wheel drive.
                    Kind::DriveShafts if transaxle && !spec.awd => continue,
                    Kind::DriveShafts => format!("{id}.drive-shafts"),
                    Kind::Differential if spec.awd => "differential.open".into(),
                    Kind::Knuckle => spec.knuckle.into(),
                    Kind::Horn => format!("horn.{}", model.horn.slug()),
                    Kind::Cluster => factory_cluster(catalogue, model, spec).0,
                    Kind::Deadening if spec.light_deadening => {
                        format!("{id}.sound-deadening.light")
                    }
                    Kind::Deadening => format!("{id}.sound-deadening"),
                    Kind::Bushings => "bushings.rubber".into(),
                    Kind::Plates if spec.plates.is_some() => "plates.camber-caster".into(),
                    Kind::Brake => {
                        let front = slot.name.contains("front");
                        format!("{id}.brake.{}", spec.brakes[usize::from(!front)])
                    }
                    Kind::Wheel => {
                        // The rim of the trim's kind; `assemble` sizes it.
                        let mut wheel = made("wheel");
                        wheel.slots[0] = Some(made(spec.rim));
                        *item = Some(wheel);
                        continue;
                    }
                    _ => continue,
                };
                *item = Some(made(&part));
            }
            // The rear subframe, and with all-wheel drive or an inline gearbox the prop
            // shaft; the limited slip (if any) at the rear with an inline gearbox, else in
            // the gearbox.
            let differential = made(if spec.limited_slip {
                "differential.limited-slip"
            } else {
                "differential.open"
            });
            let inline = catalogue.gearboxes[chassis.gearbox].kind == GearboxKind::Inline;
            let (subframe, prop) = if spec.wide || (spec.awd && !transaxle) {
                let part = if spec.wide { "wide" } else { "awd" };
                let subframe =
                    rear_subframe(catalogue, &format!("{id}.rear-subframe.{part}"), None)
                        .expect("a wide or all-wheel-drive rear subframe");
                let prop = spec.awd.then(|| made(&format!("{id}.prop-shaft")));
                (subframe, prop)
            } else {
                let rear = inline.then(|| differential.clone());
                let (subframe, prop) = factory_rear(catalogue, c, rear).expect("a rear subframe");
                // Forward from a rear transaxle.
                let forward = (spec.awd && transaxle).then(|| made(&format!("{id}.prop-shaft")));
                (subframe, prop.or(forward))
            };
            for (slot, item) in slots.iter().zip(&mut car.slots) {
                match slot.kind {
                    Kind::RearSubframe => *item = Some(subframe.clone()),
                    Kind::PropShaft => *item = prop.clone(),
                    _ => {}
                }
            }
            let mut build = CarBuild::factory_in(catalogue, c);
            build.wheels = spec.wheels;
            if let Some(name) = spec.gearbox {
                build.gearbox = (catalogue.gearboxes.iter())
                    .position(|gearbox| gearbox.name == name)
                    .unwrap_or_else(|| panic!("no gearbox {name}"));
            }
            build.final_drive = spec.final_drive.unwrap_or(build.final_drive);
            // A formula car's rear wing at its knob's factory angle (`assemble` sets it
            // from the build).
            if formula || spec.wing {
                build.wing = wing_knobs()[0].default;
            }
            let option = (chassis.engines.iter())
                .position(|code| *code == spec.engine)
                .expect("a factory engine");
            let mut parts = build.factory_engine(option);
            for &(slot, part) in spec.fitted {
                let s = (catalogue.slots.iter())
                    .position(|s| s.role == slot)
                    .unwrap_or_else(|| panic!("no slot {slot}"));
                parts.chosen[s] = (catalogue.slots[s].parts.iter())
                    .position(|p| p.name == part)
                    .unwrap_or_else(|| panic!("no {part} in {slot}"));
            }
            // The suspension kit, aligned to its camber, its springs at their factory
            // height.
            if spec.suspension > 0 {
                build.suspension = spec.suspension;
                build.camber = [0, 1].map(|axle| build.kit_camber(axle));
                let kit = slug(&catalogue.suspensions[spec.suspension].name);
                let spring = def(&format!("{id}.spring.{kit}"));
                let height = (catalogue.defs[spring].knobs.first()).map_or(0.0, |k| k.default);
                build.ride_height = [height; 2];
            }
            if let Some(camber) = spec.camber {
                build.camber = camber;
            }
            if let Some(caster) = spec.plates {
                build.plates = Some(PLATE_CAMBER);
                build.caster = caster;
            }
            // The front subframe with engine mounts for the factory engine.
            let mut front = made(&if spec.wide {
                format!("{id}.front-subframe.wide")
            } else {
                format!("{id}.front-subframe")
            });
            front.slots[0] = Some(made(&format!(
                "{id}.engine-mounts.{}",
                slug(&mounts_name(catalogue, parts.family))
            )));
            for (slot, item) in slots.iter().zip(&mut car.slots) {
                if slot.kind == Kind::FrontSubframe {
                    *item = Some(front.clone());
                }
            }
            let mut car = assemble(catalogue, Some(&car), &build, &parts).expect("a stock car");
            // A transverse gearbox on the engine's bellhousing (`assemble` fills only what
            // a car must have, and an engine needn't carry a gearbox), set up again.
            if catalogue.gearboxes[build.gearbox].kind == GearboxKind::Transverse {
                let block = crate::items::find_mut(catalogue, &mut car, Kind::LongBlock)
                    .expect("an engine");
                let def = (catalogue.defs.iter())
                    .position(|def| def.does == Does::Gearbox(build.gearbox))
                    .expect("the gearbox");
                let place = (catalogue.defs[block.def].slots.iter())
                    .position(|slot| slot.kind == Kind::Gearbox)
                    .expect("a bellhousing");
                block.slots[place] = Some(Item::new(catalogue, def, chassis.paint));
                car = assemble(catalogue, Some(&car), &build, &parts).expect("a stock car");
            }
            // The gearbox's own differential (the one `assemble` put in is open), and its
            // centre coupling where the trim has another than the stock one.
            let gearbox =
                crate::items::find_mut(catalogue, &mut car, Kind::Gearbox).expect("a gearbox");
            let holes = catalogue.defs[gearbox.def].slots.clone();
            for (slot, item) in holes.iter().zip(&mut gearbox.slots) {
                if slot.kind == Kind::Differential {
                    *item = Some(differential.clone());
                }
                if let (Kind::Centre, Some(centre)) = (slot.kind, spec.centre) {
                    *item = Some(made(centre));
                }
            }
            let own = spec.id.map_or_else(|| slug(&spec.name), String::from);
            trims.push(Trim {
                id: format!("{id}.{own}"),
                base: own == model.base,
                stock: spec.stock,
                name: format!("{} {}", chassis.name, spec.name),
                car,
            });
        }
    }
    trims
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
