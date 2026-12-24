//! What the files say of engines: a family (`<family>/family.ron`), its versions
//! (`<family>/block/*.ron`: the block and the parts the factory builds it with), the parts made
//! for it, and those any engine takes (turbos, injectors, radiators, sensors…).
//!
//! **Every part states its own figures, and every figure is one part's**; what several make
//! together is worked out in `Parts::hardware` (the displacement of bore and stroke, the
//! wastegate's spring of its boost). Where a real part would only have a share in a figure it's
//! on the part people know it by: the compression ratio is the pistons', the crankshaft's
//! inertia the flywheel's, the chamber's shape the head's ports'.
//!
//! The files are in the units people measure an engine in (mm, mm², litres, bar, cc/min), each
//! field saying its own; the simulation's are SI, made here. (Read as f64s: so every f32 the
//! simulation could have is one decimal number or another here.)

use serde::Deserialize;

use super::super::parts;
use super::{Meets, OneForm, Sort, unless};
use crate::catalogue::items::{
    crank_mount, engine_mount, exhaust_mount, head_mount, made_for, rods_mount,
};
use crate::items::{Size, pistons_for};
use crate::physics::engine::damage::MAX_CYLINDERS;
use crate::physics::engine::direct::HighPressurePump as Pump;
use crate::physics::engine::ecu::{EcuModel, INJECTOR_FLOWS, Injection, MAP_SENSORS};
use crate::physics::engine::families::Layout;
use crate::physics::engine::hardware::{
    CamDrive, CamProfile, Compressor, Diverter, Injectors as Set, Made, Turbine, Turbo as Fitted,
    Wastegate,
};
use crate::physics::engine::parts::{Change, Effect, Field, SuperchargerKit};
use crate::physics::engine::ports;

/// A part of one of the engine's kinds (`parts::slots`): which, what it's made for, and what it
/// does to an engine.
pub trait EnginePart: Sort {
    /// Its kind's place among the catalogue's engine slots.
    const SLOT: usize;
    /// The interface it goes on, if it's made for a family (or a bore, or a stroke).
    fn mount(&self) -> Option<String>;
    fn effects(&self) -> Vec<Effect>;
}

/// `field` as the part has it.
fn set(field: Field, value: f32) -> Effect {
    Effect::Change {
        field,
        change: Change::To(value),
        step: 0.0,
    }
}

/// Millimetres in metres, and their squares; litres in cubic metres, milliseconds in seconds.
pub fn mm(mm: f64) -> f32 {
    (mm / 1e3) as f32
}
/// A stroke's: divided as an f32, as the maps shipped with the game were baked for (72.9 mm isn't
/// the f32 nearest 0.0729 m).
pub fn stroke(mm: f32) -> f32 {
    mm / 1e3
}
pub fn mm2(mm2: f64) -> f32 {
    (mm2 / 1e6) as f32
}
pub fn litres(litres: f64) -> f32 {
    (litres / 1e3) as f32
}
fn ms(ms: f64) -> f32 {
    (ms / 1e3) as f32
}

/// Whether every one of `figures` is above 0.
fn above_0(figures: &[f32]) -> bool {
    figures.iter().all(|x| x.is_finite() && *x > 0.0)
}

/// Makes a block an engine part's: a kind in one form (`one_form`), in the slot `$slot`, on the
/// mount `$mount` makes of it (one it needs declared), doing `$effects`; `$wrong` as there.
macro_rules! engine_part {
    ($kind:ty, $slot:expr, $mount:expr, $effects:expr, $wrong:expr) => {
        one_form!($kind, $wrong, |made| {
            (made.mount().into_iter())
                .map(|mount| (mount, Meets::Pattern))
                .collect()
        });
        impl EnginePart for $kind {
            const SLOT: usize = $slot;
            fn mount(&self) -> Option<String> {
                let mount: fn(&Self) -> Option<String> = $mount;
                mount(self)
            }
            fn effects(&self) -> Vec<Effect> {
                let effects: fn(&Self) -> Vec<Effect> = $effects;
                effects(self)
            }
        }
    };
}

/// An engine family: engines sharing a design, and so their parts, their size and what bolts to
/// them. No product: its versions are (`Block`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Family {
    /// The file it's from, for errors.
    #[serde(skip)]
    pub file: String,
    /// Its id (`b-series`), which its parts name.
    pub id: String,
    pub name: String,
    pub about: String,
    pub layout: Layout,
    /// Along the crank, across and high, with its ancillaries (m).
    pub size: [f32; 3],
    /// A whole engine without turbos or a supercharger (kg).
    pub mass: f32,
    /// The pattern of its bellhousing: gearboxes of the same bolt to it.
    pub bellhousing: String,
    /// How long its exhaust manifold's primaries usually are (mm): a shorter or longer one is
    /// drawn as such.
    pub primaries: f64,
    /// What its rough shape is made of, with the bore, the stroke and the rods.
    pub shape: Shape,
}

/// `geometry::engine::Sizes`, in mm.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub spacing: f64,
    pub piston: f64,
    pub head: [f64; 2],
    pub sump: f64,
}

impl Shape {
    pub fn figures(&self) -> [f32; 5] {
        let [wide, high] = self.head;
        [self.spacing, self.piston, wide, high, self.sump].map(mm)
    }

    pub fn sizes(&self) -> crate::geometry::engine::Sizes {
        let [spacing, piston, wide, high, sump] = self.figures();
        crate::geometry::engine::Sizes {
            spacing,
            piston,
            head: [wide, high],
            sump,
        }
    }
}

/// An engine as the factory builds it: the block, by its code, and the parts that make a whole
/// engine of it. In the envelope: the engine's name after its code, and the bare block's box and
/// mass.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub family: String,
    /// What the factory calls the engine ("B16"): trims and ECUs name it so.
    pub code: String,
    /// mm.
    pub bore: f64,
    /// The stroke of the crankshafts it takes (mm).
    pub stroke: f32,
    /// The heat (J/K) the coolant with the block takes up, and the oil with the sump.
    pub coolant_capacity: f32,
    pub oil_capacity: f32,
    /// The fuel it's calibrated for, and its cars are filled with (RON).
    pub octane: f32,
    /// Where its wastegates start to open (bar), as the factory sets them; it matters only with
    /// a turbo.
    #[serde(default = "usual_boost")]
    pub boost: f32,
    pub exhaust: ExhaustSize,
    pub intake: IntakeSize,
    /// The radiator it's cooled by out of a car, on a test bench: its area (m²) and the share of the
    /// difference between the coolant's temperature and the air's it uses. In a car the cooling is
    /// the car's (`physics::cooling`).
    pub radiator: (f32, f32),
    pub parts: FactoryParts,
}

fn usual_boost() -> f32 {
    0.6
}

/// How much the exhaust it was measured with on the bench flows after the manifold (effective
/// areas, mm²): what an engine out of a car runs with, and what its factory tune is worked out
/// with. In a car the exhaust is the car's (`physics::exhaust`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExhaustSize {
    pub pipe: f64,
    pub catalyst: f64,
    pub silencer: f64,
}

/// The intake it was measured with on the bench, up to the throttle or the compressors: how much it
/// flows with its filter (effective area, mm²) and what the ducts past the filter hold (l); past a
/// compressor the pipes hold a few times that. In a car the intake is the car's (`physics::intake`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeSize {
    pub filter: f64,
    pub duct: f64,
    /// How much its own charge pipes flow (mm²): what its intercooler's flow is rated with. Its factory
    /// car's, measured (`geometry::intake`'s `laying` says it).
    #[serde(default)]
    pub charge: Option<f64>,
}

impl ExhaustSize {
    /// The areas (m²) of the pipe, the catalyst and the silencer.
    pub fn areas(&self) -> [f32; 3] {
        [self.pipe, self.catalyst, self.silencer].map(mm2)
    }
}

/// The parts (their ids) a factory engine is built of. What's left out isn't there: a turbo, a
/// supercharger, a knock sensor, boost control, a flex fuel sensor.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactoryParts {
    // In the block.
    pub crankshaft: String,
    pub connecting_rods: String,
    pub pistons: String,
    pub head_gasket: String,
    // The head and what's in it.
    pub head: String,
    pub camshafts: String,
    pub valve_springs: String,
    pub cam_phasers: String,
    pub porting: String,
    // The intake.
    pub intake_manifold: String,
    pub throttle_body: String,
    /// None for a carburettor, or with direct injection alone.
    #[serde(default)]
    pub injectors: Option<String>,
    // On a head with bores for them.
    #[serde(default)]
    pub direct_injectors: Option<String>,
    #[serde(default)]
    pub high_pressure_pump: Option<String>,
    // The exhaust side.
    pub exhaust_manifold: String,
    /// One on each of the manifold's mounts.
    #[serde(default)]
    pub turbo: Option<String>,
    pub lambda_sensor: String,
    // On the block.
    pub flywheel: String,
    #[serde(default)]
    pub supercharger: Option<String>,
    #[serde(default)]
    pub knock_sensor: Option<String>,
    /// None for a carburettor.
    #[serde(default)]
    pub map_sensor: Option<String>,
    #[serde(default)]
    pub boost_control: Option<String>,
    #[serde(default)]
    pub flex_sensor: Option<String>,
    // What it's tuned with, but is the car's (a trim lists its own).
    pub ecu: String,
    #[serde(default)]
    pub intercooler: Option<String>,
    #[serde(default)]
    pub diverter_valve: Option<String>,
}

impl FactoryParts {
    /// The part in each engine slot it says something for (its place in `parts::slots`, the
    /// part's id).
    pub fn slots(&self) -> Vec<(usize, &str)> {
        let all = [
            (parts::CRANKSHAFT, Some(&self.crankshaft)),
            (parts::CONNECTING_RODS, Some(&self.connecting_rods)),
            (parts::PISTONS, Some(&self.pistons)),
            (parts::HEAD_GASKET, Some(&self.head_gasket)),
            (parts::CAMSHAFTS, Some(&self.camshafts)),
            (parts::VALVE_SPRINGS, Some(&self.valve_springs)),
            (parts::CAM_PHASERS, Some(&self.cam_phasers)),
            (parts::PORTING, Some(&self.porting)),
            (parts::INTAKE_MANIFOLD, Some(&self.intake_manifold)),
            (parts::THROTTLE_BODY, Some(&self.throttle_body)),
            (parts::INJECTORS, self.injectors.as_ref()),
            (parts::DIRECT_INJECTORS, self.direct_injectors.as_ref()),
            (parts::HIGH_PRESSURE_PUMP, self.high_pressure_pump.as_ref()),
            (parts::TURBO, self.turbo.as_ref()),
            (parts::LAMBDA_SENSOR, Some(&self.lambda_sensor)),
            (parts::FLYWHEEL, Some(&self.flywheel)),
            (parts::SUPERCHARGER, self.supercharger.as_ref()),
            (parts::KNOCK_SENSOR, self.knock_sensor.as_ref()),
            (parts::MAP_SENSOR, self.map_sensor.as_ref()),
            (parts::BOOST_CONTROL, self.boost_control.as_ref()),
            (parts::FLEX_SENSOR, self.flex_sensor.as_ref()),
            (parts::INTERCOOLER, self.intercooler.as_ref()),
            (parts::DIVERTER, self.diverter_valve.as_ref()),
        ];
        (all.into_iter())
            .filter_map(|(slot, id)| Some((slot, id?.as_str())))
            .collect()
    }
}
one_form!(
    Block,
    |block| {
        let figures = [
            mm(block.bore),
            stroke(block.stroke),
            block.coolant_capacity,
            block.oil_capacity,
        ];
        let boosts = crate::items::engine_knobs()[2].clone();
        unless(above_0(&figures), "every figure of a block is above 0")
            .or_else(|| {
                unless(
                    above_0(&block.exhaust.areas()),
                    "the exhaust lets something through",
                )
            })
            .or_else(|| {
                let made = &block.intake;
                unless(
                    above_0(&[mm2(made.filter), litres(made.duct)])
                        && made.charge.is_none_or(|flows| flows > 0.0),
                    "an intake lets air through into a duct",
                )
            })
            .or_else(|| {
                unless(
                    (80.0..=110.0).contains(&block.octane),
                    "an engine runs on 80 to 110 RON",
                )
            })
            .or_else(|| {
                unless(
                    (boosts.low..=boosts.high).contains(&block.boost),
                    "a wastegate opens at 0.3 to 1.5 bar",
                )
            })
    },
    |block| {
        vec![
            (engine_mount(&block.family), Meets::Pattern),
            (
                crank_mount(&block.family, stroke(block.stroke)),
                Meets::Pattern,
            ),
            (pistons_for(&block.family, mm(block.bore)), Meets::Pattern),
            (head_mount(&block.family), Meets::Pattern),
        ]
    }
);

/// A cylinder head, cast for its family: its valves and ports, and what works the valves but the
/// cams and the springs. Any block of the family takes it; its valves are the size they are on
/// the bore it's made for.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Head {
    pub family: String,
    /// The bore it's made for (mm).
    pub bore: f64,
    pub valves: Valves,
    pub ports: Ports,
    /// Bores for injectors straight into the chambers, and a lobe on a camshaft for their
    /// high-pressure pump: it takes both (`DirectInjectors`, `HighPressurePump`).
    #[serde(default)]
    pub direct: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Valves {
    /// Where the cams are: one in the block working pushrods (`Ohv`), one over the valves
    /// (`Sohc`), one for the intakes and one for the exhausts (`Dohc`).
    pub cams: CamDrive,
    /// Per cylinder, 2 to 4 (of 3, two are intakes).
    pub count: u8,
    /// Their diameters, over the bore.
    pub intake: f32,
    pub exhaust: f32,
    /// What a spring moves: a valve with its retainer and follower and a third of the spring
    /// (kg).
    pub mass: f32,
    /// The valve's lift over the lifter's, and what moves on the cam's side of the rocker, lifter
    /// and pushrod (kg): only with pushrods.
    #[serde(default = "no_rocker")]
    pub rocker_ratio: f32,
    #[serde(default)]
    pub lifter_mass: f32,
    /// Roller followers or lifters, which drag about half what flat tappets do.
    #[serde(default)]
    pub rollers: bool,
}

fn no_rocker() -> f32 {
    1.0
}

/// The ports, as the head was cast.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ports {
    /// How much the chamber and the bore's wall crowd the valves: the share of the flow past
    /// them they take away (0: valves in the open). The figure an engine's breathing is tuned by.
    #[serde(default)]
    pub shroud: f32,
    pub intake: Port,
    pub exhaust: Port,
}

/// `ports::Port`, which says more of each figure.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    /// The throat's diameter over the valve's.
    pub throat: f32,
    /// The seat's angle (degrees).
    pub seat_angle: f32,
    /// The port's cross-section over the valve's area.
    pub area: f32,
    /// How far it turns into the valve (degrees), over a short side of this radius (over the
    /// port's diameter).
    pub turn: f32,
    pub short_turn: f32,
    /// The valve's stem over its diameter.
    pub stem: f32,
    /// Its length over the bore.
    pub length: f32,
}

impl Ports {
    pub fn cast(&self) -> ports::Ports {
        let port = |port: &Port| ports::Port {
            throat: port.throat,
            seat_angle: port.seat_angle,
            area: port.area,
            turn: port.turn,
            short_turn: port.short_turn,
            stem: port.stem,
            length: port.length,
            finish: ports::Finish::Cast,
            shroud: self.shroud,
        };
        ports::Ports {
            intake: port(&self.intake),
            exhaust: port(&self.exhaust),
        }
    }
}
one_form!(
    Head,
    |head| {
        let ports = head.ports.cast();
        let valves = &head.valves;
        unless(
            ports.intake.fine() && ports.exhaust.fine(),
            "no head has such ports",
        )
        .or_else(|| {
            unless(
                above_0(&[mm(head.bore), valves.mass]) && valves.lifter_mass >= 0.0,
                "a head's bore and its valves' mass are above 0",
            )
        })
    },
    |head| {
        let family = &head.family;
        let mut mounts = vec![
            (head_mount(family), Meets::Pattern),
            (exhaust_mount(family), Meets::Pattern),
            (made_for(family, "intake manifold"), Meets::Pattern),
            (made_for(family, "camshafts"), Meets::Pattern),
            (made_for(family, "valve springs"), Meets::Pattern),
            (made_for(family, "cam phasers"), Meets::Pattern),
        ];
        if head.direct {
            for what in ["direct injectors", "high-pressure pump"] {
                mounts.push((made_for(family, what), Meets::Pattern));
            }
        }
        mounts
    }
);

/// A crankshaft: it goes into its family's blocks made for its stroke.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crankshaft {
    pub family: String,
    /// mm.
    pub stroke: f32,
}
engine_part!(
    Crankshaft,
    parts::CRANKSHAFT,
    |crank| Some(crank_mount(&crank.family, stroke(crank.stroke))),
    |crank| vec![set(Field::Stroke, stroke(crank.stroke))],
    |crank| unless(
        above_0(&[stroke(crank.stroke)]),
        "a crankshaft has a stroke"
    )
);

/// Connecting rods, a set, made for their family's crankshafts of a stroke.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectingRods {
    pub family: String,
    /// The crankshafts' (mm).
    pub stroke: f32,
    /// Centre to centre (mm).
    pub length: f64,
    /// One's mass (kg), and the pull that breaks it (N).
    pub mass: f32,
    pub strength: f32,
}
engine_part!(
    ConnectingRods,
    parts::CONNECTING_RODS,
    |rods| Some(rods_mount(&rods.family, stroke(rods.stroke))),
    |rods| vec![
        set(Field::RodLength, mm(rods.length)),
        set(Field::RodMass, rods.mass),
        set(Field::RodStrength, rods.strength),
    ],
    |rods| unless(
        above_0(&[
            stroke(rods.stroke),
            mm(rods.length),
            rods.mass,
            rods.strength
        ]),
        "every figure of a rod is above 0"
    )
);

/// Pistons, a set with their pins and rings, made for their family's blocks of a bore (sold in
/// its oversizes too).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pistons {
    pub family: String,
    /// mm.
    pub bore: f64,
    /// What their crowns make the compression ratio in the engine they're made for (the
    /// chamber and the deck have their share in it, but the pistons are what one swaps for
    /// another).
    pub compression: f32,
    /// One's mass (kg).
    pub mass: f32,
    /// How much more knock they take than plain cast ones, and the highest mean speed they, their
    /// rings and the bearings take (m/s).
    pub toughness: f32,
    pub speed: f32,
}
engine_part!(
    Pistons,
    parts::PISTONS,
    |pistons| Some(pistons_for(&pistons.family, mm(pistons.bore))),
    |pistons| vec![
        set(Field::CompressionRatio, pistons.compression),
        set(Field::PistonMass, pistons.mass),
        set(Field::PistonToughness, pistons.toughness),
        set(Field::PistonSpeed, pistons.speed),
    ],
    |pistons| unless(
        above_0(&[mm(pistons.bore), pistons.mass, pistons.toughness])
            && (5.0..=20.0).contains(&pistons.compression)
            && (10.0..=40.0).contains(&pistons.speed),
        "pistons make 5 to 20:1 and take 10 to 40 m/s, and the rest is above 0"
    )
);

/// A head gasket, and the highest cylinder pressure it seals for good (bar).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadGasket {
    pub family: String,
    pub seals: f64,
}
engine_part!(
    HeadGasket,
    parts::HEAD_GASKET,
    |gasket| Some(made_for(&gasket.family, "head gasket")),
    |gasket| vec![set(Field::HeadGasket, (gasket.seals * 1e5) as f32)],
    |gasket| unless(gasket.seals > 0.0, "a gasket seals some pressure")
);

/// The camshafts, whatever number the head has: one profile, or two to switch between (the
/// milder first).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camshafts {
    pub family: String,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// How long the valves are open (crank degrees).
    pub intake: f32,
    pub exhaust: f32,
    /// Between the intake and the exhaust lobes' centres (cam degrees).
    pub separation: f32,
    /// The valves' (mm).
    pub lift: f64,
}

impl Profile {
    fn profile(&self) -> CamProfile {
        CamProfile {
            intake_duration: self.intake,
            exhaust_duration: self.exhaust,
            lobe_separation: self.separation,
            lift: mm(self.lift),
        }
    }
}
engine_part!(
    Camshafts,
    parts::CAMSHAFTS,
    |cams| Some(made_for(&cams.family, "camshafts")),
    |cams| match cams.profiles[..] {
        [mild, ref wild @ ..] => vec![Effect::Cams {
            mild: mild.profile(),
            wild: wild.first().map(Profile::profile),
        }],
        [] => Vec::new(),
    },
    |cams| {
        let fine = |p: &Profile| above_0(&[p.intake, p.exhaust, p.separation, mm(p.lift)]);
        unless(
            (1..=2).contains(&cams.profiles.len()) && cams.profiles.iter().all(fine),
            "camshafts have one profile or two, every figure above 0",
        )
    }
);

/// Valve springs: one's force with the valve shut (N) and its rate (N/mm).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValveSprings {
    pub family: String,
    pub seat: f32,
    pub rate: f64,
}
engine_part!(
    ValveSprings,
    parts::VALVE_SPRINGS,
    |springs| Some(made_for(&springs.family, "valve springs")),
    |springs| vec![
        set(Field::SeatForce, springs.seat),
        set(Field::SpringRate, (springs.rate * 1e3) as f32),
    ],
    |springs| unless(
        springs.seat > 0.0 && springs.rate > 0.0,
        "a spring pushes, and more the further"
    )
);

/// What turns the cams: plain sprockets (0), or phasers that advance the intake and retard the
/// exhaust cam by so much (crank degrees).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CamPhasers {
    pub family: String,
    pub intake: f32,
    pub exhaust: f32,
}
engine_part!(
    CamPhasers,
    parts::CAM_PHASERS,
    |phasers| Some(made_for(&phasers.family, "cam phasers")),
    |phasers| vec![
        set(Field::IntakePhasing, phasers.intake),
        set(Field::ExhaustPhasing, phasers.exhaust),
    ],
    |phasers| unless(
        [phasers.intake, phasers.exhaust]
            .iter()
            .all(|x| (0.0..=90.0).contains(x)),
        "phasers turn a cam 0 to 90 degrees"
    )
);

/// The work done on a head's ports: none so far, they stay as the head was cast (`Head`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Porting {}
engine_part!(Porting, parts::PORTING, |_| None, |_| Vec::new(), |_| None);

/// An intake manifold: its runners' length, plenum to valve (mm), and the plenum's volume with
/// them (l).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeManifold {
    pub family: String,
    pub runners: f64,
    pub plenum: f64,
    /// Bosses for injectors in its runners: none on an engine only injected directly.
    #[serde(default = "with_bosses")]
    pub bosses: bool,
}

fn with_bosses() -> bool {
    true
}

engine_part!(
    IntakeManifold,
    parts::INTAKE_MANIFOLD,
    |made| Some(made_for(&made.family, "intake manifold")),
    |made| vec![
        set(Field::RunnerLength, mm(made.runners)),
        set(Field::PlenumVolume, litres(made.plenum)),
    ],
    |made| unless(
        above_0(&[mm(made.runners), litres(made.plenum)]),
        "an intake manifold has runners and a plenum"
    )
);

/// A throttle body: its bore (mm), and the idle air valve's flow area, fully open (mm²). Of a
/// carburetted engine, what the carburettor sits on.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThrottleBody {
    pub family: String,
    pub diameter: f64,
    pub idle_valve: f64,
}
engine_part!(
    ThrottleBody,
    parts::THROTTLE_BODY,
    |made| Some(made_for(&made.family, "throttle body")),
    |made| vec![
        set(Field::ThrottleDiameter, mm(made.diameter)),
        set(Field::IdleValveArea, mm2(made.idle_valve)),
    ],
    |made| unless(
        above_0(&[mm(made.diameter), mm2(made.idle_valve)]),
        "a throttle body has a bore and an idle valve"
    )
);

/// Fuel injectors, a set for a family's rail: each one's flow held open (cc/min), and how long it
/// takes to open (ms).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Injectors {
    pub family: String,
    pub flow: f32,
    pub dead: f64,
}
engine_part!(
    Injectors,
    parts::INJECTORS,
    |made| Some(made_for(&made.family, "injectors")),
    |made| vec![Effect::Injectors(Set {
        flow: made.flow,
        dead: ms(made.dead),
    })],
    |made| unless(
        above_0(&[made.flow]) && (0.0..=5.0).contains(&made.dead),
        "an injector flows something, and opens within 5 ms"
    )
);

/// Injectors straight into the cylinders, a set for a family's heads with bores for them: each one's
/// flow held open with the rail at 100 bar (cc/min; it goes with the pressure's root), and how long
/// it takes to open (ms).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectInjectors {
    pub family: String,
    pub flow: f32,
    pub dead: f64,
}
engine_part!(
    DirectInjectors,
    parts::DIRECT_INJECTORS,
    |made| Some(made_for(&made.family, "direct injectors")),
    |made| vec![Effect::DirectInjectors(Set {
        flow: made.flow,
        dead: ms(made.dead),
    })],
    |made| unless(
        INJECTOR_FLOWS.contains(&made.flow) && (0.0..=3.0).contains(&made.dead),
        "a direct injector flows 50 to 3000 cc/min, and opens within 3 ms"
    )
);

/// The pump on a family's heads that feeds direct injectors, worked by a camshaft: how many lobes
/// work it a turn of the cam, what a stroke of it sweeps (mm³), and the most it holds in the rail
/// (bar).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HighPressurePump {
    pub family: String,
    pub lobes: u32,
    pub stroke: f64,
    pub pressure: f32,
}

impl HighPressurePump {
    fn pump(&self) -> Pump {
        Pump {
            sweeps: (self.stroke * f64::from(self.lobes) / 1e3) as f32,
            pressure: self.pressure,
        }
    }
}
engine_part!(
    HighPressurePump,
    parts::HIGH_PRESSURE_PUMP,
    |made| Some(made_for(&made.family, "high-pressure pump")),
    |made| vec![Effect::HighPressurePump(made.pump())],
    |made| unless(
        (1..=8).contains(&made.lobes) && made.pump().fine(),
        "a high-pressure pump sweeps something and holds 50 to 350 bar"
    )
);

/// An exhaust manifold or header, made for a family (a V's or a flat engine's: the pair).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExhaustManifold {
    pub family: String,
    /// How long the primaries are, valve to collector (mm).
    pub primaries: f64,
    /// How wide each primary is inside (mm). A factory manifold's is as wide as its engine's exhaust
    /// ports together, to the last digit: that's what its maps are baked with
    /// (`factory_primaries_are_as_wide_as_the_ports` says it).
    pub bore: f64,
    /// Bent of tubes, cast with the primaries merging early, or cast in pairs (a 4-2-1).
    pub made: Made,
    /// How many collectors they gather into: one, or one for each bank.
    pub branches: u32,
    /// Whether each ends in a turbo's mount.
    #[serde(default)]
    pub turbos: bool,
    /// How wide each collector's flange for the exhaust is, inside (mm; on a turbo it's the
    /// turbine's outlet that the exhaust goes on).
    pub outlet: f32,
    /// Where along a cast one its turbo is, on an inline engine: from the middle, by the block's length,
    /// a transverse engine's away from the gearbox (as usual if not said).
    #[serde(default)]
    pub aside: Option<f32>,
}
one_form!(
    ExhaustManifold,
    |made| unless(
        (50.0..=3000.0).contains(&made.primaries)
            && (5.0..=200.0).contains(&made.bore)
            && (1..=MAX_CYLINDERS as u32).contains(&made.branches)
            && (15.0..=200.0).contains(&made.outlet)
            && made.aside.is_none_or(|aside| aside.abs() <= 0.4),
        "a manifold's primaries are 50 to 3000 mm long and 5 to 200 mm wide, into one branch at least, its flange 15 to \
         200 mm wide, its turbo within 0.4 of the block's length from the middle"
    ),
    |made| vec![(exhaust_mount(&made.family), Meets::Pattern)]
);

/// A turbo, the same on any engine: its wheels (each one's diameter at the tip, mm, and best
/// efficiency), the turbine's flow area (mm²), the shaft's inertia with both wheels (kg·m²), and
/// its wastegate's flow area, fully open (mm²). A diverter valve on it is as big as its housing's
/// port for one (mm²).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turbo {
    pub compressor: CompressorWheel,
    pub turbine: TurbineWheel,
    pub inertia: f32,
    pub wastegate: f64,
    pub diverter: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompressorWheel {
    pub diameter: f64,
    pub efficiency: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurbineWheel {
    pub diameter: f64,
    pub area: f64,
    pub efficiency: f32,
}

/// What's alike on every turbo: how its compressor's wheel moves air (`hardware::Compressor`),
/// and how much more boost than their springs hold opens its valves fully (Pa).
pub const COMPRESSOR_HEAD: f32 = 0.7;
pub const COMPRESSOR_CHOKE: f32 = 0.29;
pub const WASTEGATE_SPAN: f32 = 0.12e5;
pub const DIVERTER_OPENS: f32 = 0.3e5;
pub const DIVERTER_SPAN: f32 = 0.2e5;

engine_part!(
    Turbo,
    parts::TURBO,
    |_| None,
    |turbo| vec![Effect::Turbo(Fitted {
        compressor: Compressor {
            diameter: mm(turbo.compressor.diameter),
            head: COMPRESSOR_HEAD,
            choke: COMPRESSOR_CHOKE,
            efficiency: turbo.compressor.efficiency,
        },
        turbine: Turbine {
            diameter: mm(turbo.turbine.diameter),
            area: mm2(turbo.turbine.area),
            efficiency: turbo.turbine.efficiency,
        },
        inertia: turbo.inertia,
        wastegate: Wastegate {
            area: mm2(turbo.wastegate),
            // (Set by the engine's boost.)
            spring: 0.6e5,
            span: WASTEGATE_SPAN,
        },
        diverter: Some(Diverter {
            area: mm2(turbo.diverter),
            opens: DIVERTER_OPENS,
            span: DIVERTER_SPAN,
            vents: false,
        }),
    })],
    |turbo| {
        let (compressor, turbine) = (&turbo.compressor, &turbo.turbine);
        let figures = [
            mm(compressor.diameter),
            mm(turbine.diameter),
            mm2(turbine.area),
            turbo.inertia,
            mm2(turbo.wastegate),
            mm2(turbo.diverter),
        ];
        let share = |x: f32| x > 0.0 && x < 1.0;
        unless(
            above_0(&figures) && share(compressor.efficiency) && share(turbine.efficiency),
            "every figure of a turbo is above 0, its efficiencies below 1",
        )
    }
);

/// A centrifugal supercharger, the same on any engine: its impeller's diameter (mm), how much
/// faster than the crank it turns, and what its belt and bearings drag at the crank (N·m, and
/// more per 1000 rpm).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supercharger {
    pub impeller: f64,
    pub ratio: f32,
    pub drag: [f32; 2],
}
engine_part!(
    Supercharger,
    parts::SUPERCHARGER,
    |_| None,
    |made| vec![Effect::Supercharger(SuperchargerKit {
        roots: false,
        displacement: 0.0,
        leak: 0.0,
        impeller: mm(made.impeller),
        ratio: made.ratio,
        drag: made.drag,
        size: Some(1.0),
    })],
    |made| unless(
        above_0(&[mm(made.impeller), made.ratio]) && made.drag.iter().all(|x| *x >= 0.0),
        "every figure of a supercharger is above 0"
    )
);

/// An intercooler for any engine (`physics::cooling::Cooler`): what it does is its core's and the
/// air's that gets to it in its car.
pub use crate::physics::cooling::Cooler as Intercooler;
engine_part!(
    Intercooler,
    parts::INTERCOOLER,
    |_| None,
    |made| vec![Effect::Cooler(*made)],
    |made| unless(
        made.fine(),
        "an intercooler's core is 50 to 2000 mm wide, to 1000 high and 5 to 200 thick"
    )
);

/// A diverter valve, as big as its turbo takes it (`Turbo::diverter`): whether it vents to the
/// open air (a blow-off valve) or back to the compressor's inlet.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiverterValve {
    pub vents: bool,
}
engine_part!(
    DiverterValve,
    parts::DIVERTER,
    |_| None,
    |valve| if valve.vents {
        vec![Effect::Vented]
    } else {
        Vec::new()
    },
    |_| None
);

/// A flywheel, made for a family's crankshafts: its inertia with the crank's (kg·m²).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flywheel {
    pub family: String,
    pub inertia: f32,
}
engine_part!(
    Flywheel,
    parts::FLYWHEEL,
    |flywheel| Some(made_for(&flywheel.family, "flywheel")),
    |flywheel| vec![set(Field::Inertia, flywheel.inertia)],
    |flywheel| unless(above_0(&[flywheel.inertia]), "a flywheel has some inertia")
);

/// A lambda sensor: one that reads λ (`wideband`), or only rich or lean of 1.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LambdaSensor {
    pub wideband: bool,
}
engine_part!(
    LambdaSensor,
    parts::LAMBDA_SENSOR,
    |_| None,
    |sensor| if sensor.wideband {
        vec![Effect::Wideband]
    } else {
        Vec::new()
    },
    |_| None
);

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnockSensor {}
engine_part!(
    KnockSensor,
    parts::KNOCK_SENSOR,
    |_| None,
    |_| vec![Effect::KnockSensor],
    |_| None
);

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EgtProbe {}
engine_part!(
    EgtProbe,
    parts::EGT_PROBE,
    |_| None,
    |_| vec![Effect::EgtProbe],
    |_| None
);

/// An intake pressure sensor for any engine: how far it reads (bar absolute).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapSensor {
    pub range: f64,
}
engine_part!(
    MapSensor,
    parts::MAP_SENSOR,
    |_| None,
    |sensor| vec![Effect::MapSensor((sensor.range * 1e5) as f32)],
    |sensor| {
        let range = (sensor.range * 1e5) as f32;
        unless(
            MAP_SENSORS.contains(&range),
            "an intake pressure sensor reads up to 1 to 5 bar absolute",
        )
    }
);

/// A boost control solenoid for any turbo engine's wastegates.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoostSolenoid {}
engine_part!(
    BoostSolenoid,
    parts::BOOST_CONTROL,
    |_| None,
    |_| vec![Effect::BoostSolenoid],
    |_| None
);

/// A flex fuel sensor for any engine's fuel line.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlexSensor {}
engine_part!(
    FlexSensor,
    parts::FLEX_SENSOR,
    |_| None,
    |_| vec![Effect::FlexSensor],
    |_| None
);

/// A radiator for any engine (`physics::cooling::Radiator`).
pub use crate::physics::cooling::Radiator;
engine_part!(
    Radiator,
    parts::RADIATOR,
    |_| None,
    |made| vec![Effect::Radiator(*made)],
    |made| unless(
        made.fine(),
        "a radiator's core is 50 to 2000 mm wide, to 1000 high and 5 to 200 thick, of 1 to 6 rows"
    )
);

/// Electric fans for a radiator's back.
pub use crate::physics::cooling::Fans;
one_form!(Fans, |made| unless(
    made.fine(),
    "fans are 50 to 1000 mm wide, draw some air, and switch off no hotter than they switch on"
));

/// An ECU: what it can do (`ecu::EcuModel`, which says more of each feature). A factory one
/// (`tuned_for`: the engine's code) comes with the tune worked out from its engine's maps as the
/// server starts, and only a dyno flashes it with another; the others are tuned by their owners.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ecu {
    #[serde(default)]
    pub tuned_for: Option<String>,
    /// The most it fires.
    pub cylinders: u32,
    /// Switches between two cam profiles.
    #[serde(default)]
    pub switching: bool,
    /// Drives cam phasers.
    #[serde(default)]
    pub phasers: bool,
    /// Uses a wideband sensor's reading.
    #[serde(default)]
    pub wideband: bool,
    /// Listens to a knock sensor and pulls the spark.
    #[serde(default)]
    pub knock: bool,
    /// Protects a turbine by an EGT probe.
    #[serde(default)]
    pub egt: bool,
    /// Drives a boost control solenoid.
    #[serde(default)]
    pub boost: bool,
    /// It's a carburettor and distributor, set by its jets and advance.
    #[serde(default)]
    pub carburettor: bool,
    /// The manifold pressure (bar absolute) and the revs (rpm) its maps reach.
    pub pressure: f64,
    #[serde(default = "usual_revs")]
    pub revs: u32,
    /// Records logs.
    #[serde(default)]
    pub logging: bool,
    /// The injectors it drives (`Port`, `Direct` or `Both`).
    #[serde(default)]
    pub injection: Injection,
    /// Reads a flex fuel sensor; has launch control; cuts the ignition for a shift with the
    /// throttle open.
    #[serde(default)]
    pub flex: bool,
    #[serde(default)]
    pub launch: bool,
    #[serde(default)]
    pub flat_shift: bool,
}

fn usual_revs() -> u32 {
    9000
}

impl Ecu {
    pub fn model(&self) -> EcuModel {
        EcuModel {
            cylinders: self.cylinders,
            switching: self.switching,
            phasers: self.phasers,
            wideband: self.wideband,
            flashed: self.tuned_for.is_some(),
            carburettor: self.carburettor,
            knock: self.knock,
            egt: self.egt,
            boost: self.boost,
            pressure: (self.pressure * 100.0).round() as u32,
            revs: self.revs,
            logging: self.logging,
            injection: self.injection,
            flex: self.flex,
            launch: self.launch,
            flat_shift: self.flat_shift,
        }
    }
}
one_form!(Ecu, |ecu| unless(
    (1..=MAX_CYLINDERS as u32).contains(&ecu.cylinders),
    "an ECU fires a cylinder at least, and only so many"
)
.or_else(|| unless(
    (1.0..=5.0).contains(&ecu.pressure) && (3000..=15_000).contains(&ecu.revs),
    "an ECU's maps reach 1 to 5 bar absolute and 3000 to 15000 rpm"
)));

/// Engine mounts, made for a chassis' front subframe (`interfaces`) on one side and an engine
/// family on the other: they carry the engine.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineMounts {
    pub family: String,
    /// How far from where mounts usually put an engine (`geometry::engine::seat`) these do, in m:
    /// back, right and up.
    #[serde(default)]
    pub moved: [f32; 3],
    /// How far from where the car has the bolts for it the gearbox's mount can be that comes with
    /// them (mm).
    pub gearbox: f32,
}
one_form!(
    EngineMounts,
    |mounts| unless(
        mounts.moved.iter().all(|by| by.abs() <= 0.5) && (0.0..=2000.0).contains(&mounts.gearbox),
        "mounts move an engine half a metre at most, and reach 2 m for the gearbox's"
    ),
    |mounts| vec![(engine_mount(&mounts.family), Meets::Pattern)]
);
