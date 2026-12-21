//! The built-in catalogue's engine parts and tire compounds.

use super::{CENTRIFUGAL, EXHAUST, ROOTS, SUPERCHARGER_SLOT, TURBO_SLOT, TireCompound};
use crate::physics::engine::hardware::{Injectors, Intercooler};
use crate::physics::engine::parts::{
    Change, Effect, Field, Needs, Part, Porting, Readout, Regrind, Slot, SuperchargerKit, TurboKit,
};
use crate::physics::engine::ports::Finish;
use crate::physics::tire::{CLASSIC, COMPOUNDS, RACE, SPORT, STREET, TOURING};

/// The engine's insides: the pistons (on the rods), the crankshaft (in the block), the
/// connecting rods (on the crank) and the head gasket (on the block).
pub const PISTONS: usize = 0;
pub const CRANKSHAFT: usize = 1;
pub const CONNECTING_RODS: usize = 2;
pub const HEAD_GASKET: usize = 3;
/// The pistons' parts are the cast ones (stock, low and high compression), race (forged
/// only), then the forged stock, low and high compression ones: each of the first four's
/// forged one, by its place.
pub const FORGED_PISTONS: [usize; 4] = [4, 5, 6, 3];
/// The connecting rods' parts are cast and forged.
pub const FORGED_RODS: usize = 1;
/// The head's: the camshafts, the valve springs, the cam phasers and the porting.
pub const CAMSHAFTS: usize = 4;
pub const VALVE_SPRINGS: usize = 5;
pub const CAM_PHASERS: usize = 6;
pub const PORTING: usize = 18;
/// The intake manifold's, the air filter's and the throttle body's slots.
pub const INTAKE_MANIFOLD: usize = 7;
pub const AIR_FILTER: usize = 8;
pub const THROTTLE_BODY: usize = 9;
/// The turbos' slot (they go on the exhaust manifold's mounts) and the superchargers'.
pub const TURBO: usize = 10;
pub const SUPERCHARGER: usize = 11;
/// The diverter valve's slot: it only matters with a turbo.
pub use super::DIVERTER;
/// The intercooler's slot: it only matters with a turbo or a supercharger.
pub use super::INTERCOOLER;
/// The "None" parts of the intercooler's and the diverter valve's slots.
pub const NO_INTERCOOLER: usize = 0;
pub const NO_DIVERTER: usize = 2;
/// The radiator's slot (in the car).
pub use super::RADIATOR;

/// The intercoolers there are, for any engine (user's decision), the smallest first:
/// name, effectiveness and flow area (m²). A car has room in its nose for so many of
/// them (`Chassis::room`). Each is in the slot after "None".
pub const INTERCOOLERS: [(&str, f32, f32); 4] = [
    ("Small", 0.7, 2.5e-3),
    ("Medium", 0.75, 3.5e-3),
    ("Large", 0.8, 5e-3),
    ("Very large", 0.85, 7e-3),
];
/// The large intercooler's place in its slot: the D23T's and the K20S's.
pub const LARGE_INTERCOOLER: usize = 3;

/// The radiators there are, for any engine, the smallest first: name, frontal area (m²)
/// and effectiveness (a race radiator's aluminium core gets rid of more). A car has room
/// for so many of them (`Chassis::room`); each factory engine comes with the one nearest
/// its own (`radiator_part`).
pub const RADIATORS: [(&str, f32, f32); 8] = [
    ("Small", 0.24, 0.6),
    ("Medium", 0.30, 0.6),
    ("Large", 0.36, 0.6),
    ("Race", 0.48, 0.7),
    ("Extra large", 0.75, 0.6),
    ("Race, extra large", 1.0, 0.7),
    ("Huge", 1.2, 0.6),
    ("Race, huge", 1.6, 0.7),
];

/// The radiator nearest in size to one of `area` (m²): its place in the slot.
pub fn radiator_part(area: f32) -> usize {
    let off = |&(_, a, _): &(&str, f32, f32)| (a - area).abs();
    (0..RADIATORS.len())
        .min_by(|&a, &b| off(&RADIATORS[a]).total_cmp(&off(&RADIATORS[b])))
        .unwrap_or(0)
}
/// The flywheel's slot (on the block).
pub const FLYWHEEL: usize = 17;
/// The lambda sensor's slot (on the exhaust manifold).
pub const LAMBDA_SENSOR: usize = 19;
/// The injectors' slot (on the intake manifold).
pub const INJECTORS: usize = 21;
/// The knock sensor's slot (on the block).
pub const KNOCK_SENSOR: usize = 22;
/// The Roots blower's slot (on its family's blower manifold, `BLOWER_MANIFOLD`).
pub const ROOTS_BLOWER: usize = 23;
/// The EGT probe's slot (on the exhaust manifold).
pub const EGT_PROBE: usize = 24;
/// Where the slots stand in `slots`, by their roles (checked as they're made): the code
/// names them by the constants above, everything else by their roles.
const PLACES: [(usize, &str); 25] = [
    (PISTONS, "pistons"),
    (CRANKSHAFT, "crankshaft"),
    (CONNECTING_RODS, "connecting-rods"),
    (HEAD_GASKET, "head-gasket"),
    (CAMSHAFTS, "camshafts"),
    (VALVE_SPRINGS, "valve-springs"),
    (CAM_PHASERS, "cam-phasers"),
    (INTAKE_MANIFOLD, "intake-manifold"),
    (AIR_FILTER, "air-filter"),
    (THROTTLE_BODY, "throttle-body"),
    (TURBO, "turbo"),
    (SUPERCHARGER, "supercharger"),
    (INTERCOOLER, "intercooler"),
    (EXHAUST[0], "catalyst"),
    (EXHAUST[1], "silencer"),
    (EXHAUST[2], "exhaust-pipe"),
    (RADIATOR, "radiator"),
    (FLYWHEEL, "flywheel"),
    (PORTING, "porting"),
    (LAMBDA_SENSOR, "lambda-sensor"),
    (DIVERTER, "diverter-valve"),
    (INJECTORS, "injectors"),
    (KNOCK_SENSOR, "knock-sensor"),
    (ROOTS_BLOWER, "roots-blower"),
    (EGT_PROBE, "egt-probe"),
];
/// The intake manifold a Roots blower sits on (each family's own), in its slot.
pub const BLOWER_MANIFOLD: usize = 3;

/// The factory versions with a knock sensor (their stock ECUs do knock control): the K
/// family, the D and H families and the B16R. The 8-valve B series, the R80 and the
/// carburetted F47 have none.
pub const KNOCK_SENSED: [&str; 12] = [
    "B16R", "K20", "K20R", "K24", "K20S", "D23T", "H50", "T15", "T16T", "S36", "S40", "S37T",
];

/// Every factory version's injectors, by its code: the flow (cc/min) of the set it comes
/// with (one of `INJECTOR_SETS`), the nearest to holding them open about 80 % of the time
/// where the factory engine flat out burns the most fuel. The carburetted F47 has none.
pub const FACTORY_INJECTORS: [(&str, f32); 16] = [
    ("B16", 140.0),
    ("B20", 170.0),
    ("B16R", 260.0),
    ("R80", 290.0),
    ("K20", 240.0),
    ("K20R", 310.0),
    ("K24", 260.0),
    ("D23T", 630.0),
    ("H50", 350.0),
    ("K20S", 550.0),
    ("N16", 190.0),
    ("T15", 260.0),
    ("T16T", 630.0),
    ("S36", 350.0),
    ("S40", 550.0),
    ("S37T", 750.0),
];
/// The sets of injectors there are, for any engine: flow (cc/min) and dead time (s),
/// which grows a little with the size.
pub const INJECTOR_SETS: [(f32, f32); 14] = [
    (140.0, 0.9e-3),
    (170.0, 0.9e-3),
    (190.0, 0.9e-3),
    (240.0, 0.9e-3),
    (260.0, 0.9e-3),
    (290.0, 0.9e-3),
    (310.0, 0.95e-3),
    (350.0, 0.95e-3),
    (440.0, 1.0e-3),
    (550.0, 1.05e-3),
    (630.0, 1.08e-3),
    (750.0, 1.1e-3),
    (1000.0, 1.15e-3),
    (1300.0, 1.2e-3),
];

/// The injectors' parts: none (stock, standing for none fitted), then each set named by
/// its flow ("440 cc/min").
fn injectors() -> Vec<Part> {
    let set = |&(flow, dead): &(f32, f32)| Part {
        name: injectors_name(flow),
        effects: vec![Effect::Injectors(Injectors { flow, dead })],
    };
    std::iter::once(part("None", &[]))
        .chain(INJECTOR_SETS.iter().map(set))
        .collect()
}

/// The name of the set of injectors flowing `flow` (cc/min): "440 cc/min".
fn injectors_name(flow: f32) -> String {
    format!("{flow:.0} cc/min")
}

/// The place in the injectors' slot of the part named `name` ("440 cc/min"), or of the
/// set the factory version with the code `name` comes with, or 0 (none) if there's no
/// such part.
pub fn injectors_part(name: &str) -> usize {
    let factory = (FACTORY_INJECTORS.iter()).find(|(code, _)| *code == name);
    let name = factory.map_or(name.to_string(), |&(_, flow)| injectors_name(flow));
    (injectors().iter())
        .position(|part| part.name == name)
        .unwrap_or(0)
}

pub fn compounds() -> Vec<TireCompound> {
    let compound = |rubber: usize, name: &str, about: &str| TireCompound {
        name: name.into(),
        about: about.into(),
        rubber: COMPOUNDS[rubber],
    };
    vec![
        compound(
            TOURING,
            "Touring",
            "Made to last and to roll easily: grips from cold and never overheats on the \
             road, but has the least grip and lets go early",
        ),
        compound(
            STREET,
            "Street",
            "Grips from cold and lasts, and lets go gently past the limit, but overheats \
             when driven hard for long",
        ),
        compound(
            SPORT,
            "Sport",
            "More grip and sharper, with a higher working temperature and faster wear",
        ),
        compound(
            RACE,
            "Race",
            "The most grip once hot, little when cold; peaks early and drops off past \
             it, and wears fast",
        ),
        compound(
            CLASSIC,
            "Classic",
            "A sixties car's tire in today's sizes: a hard compound with little grip that \
             lets go early and softly, easy to feel; lasts long",
        ),
    ]
}

fn part(name: &str, effects: &[Effect]) -> Part {
    Part {
        name: name.into(),
        effects: effects.to_vec(),
    }
}

fn stock() -> Part {
    part("Stock", &[])
}

/// The slot known as `role`, whose stock part is the one of `parts` called `stock`.
fn slot(
    role: &str,
    name: &str,
    about: &str,
    readout: Readout,
    stock: &str,
    parts: Vec<Part>,
) -> Slot {
    Slot {
        role: role.into(),
        name: name.into(),
        about: about.into(),
        stock: (parts.iter().position(|part| part.name == stock))
            .unwrap_or_else(|| panic!("no {stock} among the {role} parts")),
        parts,
        readout,
        needs: Needs::Nothing,
        mounted: false,
    }
}

/// `field` times `by`, rounded to `step` (none for 0).
const fn times(field: Field, by: f32, step: f32) -> Effect {
    Effect::Change {
        field,
        change: Change::Times(by),
        step,
    }
}

const fn set(field: Field, value: f32) -> Effect {
    Effect::Change {
        field,
        change: Change::To(value),
        step: 0.0,
    }
}

const fn at_least(field: Field, value: f32) -> Effect {
    Effect::Change {
        field,
        change: Change::AtLeast(value),
        step: 0.0,
    }
}

const fn compression(change: f32) -> Effect {
    Effect::Change {
        field: Field::CompressionRatio,
        change: Change::Plus(change),
        step: 0.1,
    }
}

const fn regrind(duration: f32, separation: f32, lift: f32) -> Regrind {
    Regrind {
        duration,
        separation,
        lift,
    }
}

/// Valve springs with this many times the seat force and rate, and moving mass.
const fn springs(seat_force: f32, rate: f32, mass: f32) -> [Effect; 3] {
    [
        times(Field::SeatForce, seat_force, 1.0),
        times(Field::SpringRate, rate, 100.0),
        times(Field::ValveMass, mass, 1e-3),
    ]
}

/// Highest mean piston speed forged pistons take (m/s; cast ones `PISTON_SPEED`).
pub const FORGED_PISTON_SPEED: f32 = 27.0;

const FORGED_RODS_EFFECTS: [Effect; 2] = [
    times(Field::RodStrength, 1.4, 100.0),
    times(Field::RodMass, 0.917, 1e-3),
];

const FORGED_PISTONS_EFFECTS: [Effect; 3] = [
    times(Field::PistonMass, 0.857, 1e-3),
    set(Field::PistonToughness, 2.0),
    set(Field::PistonSpeed, FORGED_PISTON_SPEED),
];

/// The turbos' sizes: each flows √2 times the one before (`TurboKit::size`); the second
/// is the 1.6 four's turbo (`Parts::turbo`), the third about the D23T's.
pub const TURBO_SIZES: [f32; 6] = [0.566, 0.8, 1.131, 1.6, 2.263, 3.2];

/// The turbo of size `size` (`TURBO_SIZES`): all are made alike, a 2-litre's turbo scaled.
const fn turbo(size: f32) -> Effect {
    Effect::Turbo(TurboKit {
        compressor: 0.05,
        turbine: 0.054,
        turbine_area: 6e-4,
        inertia: 2.5e-5,
        wastegate: 3e-4,
        size,
    })
}

/// The turbos' parts: none, then each size named by its compressor wheel's diameter ("53
/// mm").
fn turbos() -> Vec<Part> {
    let sized = |&size: &f32| Part {
        name: format!("{:.0} mm", 50.0 * size.sqrt()),
        effects: vec![turbo(size)],
    };
    std::iter::once(part("None", &[]))
        .chain(TURBO_SIZES.iter().map(sized))
        .collect()
}

pub fn slots() -> Vec<Slot> {
    use Field::*;
    let slots = vec![
        slot(
            "pistons",
            "Pistons",
            "Made for their engine and its bore. Compression ratio: more is more \
             efficient, but knocks earlier. Forged pistons are lighter (easing the rods), \
             take more knock and a higher piston speed",
            Readout::Compression,
            "Stock (cast)",
            vec![
                part("Stock (cast)", &[]),
                part("Low compression (cast)", &[compression(-1.7)]),
                part("High compression (cast)", &[compression(1.0)]),
                part(
                    "Race (forged)",
                    &[
                        compression(2.0),
                        FORGED_PISTONS_EFFECTS[0],
                        FORGED_PISTONS_EFFECTS[1],
                        FORGED_PISTONS_EFFECTS[2],
                    ],
                ),
                part("Stock (forged)", &FORGED_PISTONS_EFFECTS),
                part(
                    "Low compression (forged)",
                    &[
                        compression(-1.7),
                        FORGED_PISTONS_EFFECTS[0],
                        FORGED_PISTONS_EFFECTS[1],
                        FORGED_PISTONS_EFFECTS[2],
                    ],
                ),
                part(
                    "High compression (forged)",
                    &[
                        compression(1.0),
                        FORGED_PISTONS_EFFECTS[0],
                        FORGED_PISTONS_EFFECTS[1],
                        FORGED_PISTONS_EFFECTS[2],
                    ],
                ),
            ],
        ),
        slot(
            "crankshaft",
            "Crankshaft",
            "Stroke: a longer one makes a bigger engine; the pistons move faster, so it \
             revs less, and its rods are shorter (they pull harder at high rpm)",
            Readout::Crank,
            "Stock",
            vec![
                stock(),
                part("Short stroke", &[times(Stroke, 0.93, 1e-4)]),
                part("Stroker", &[times(Stroke, 1.07, 1e-4)]),
            ],
        ),
        slot(
            "connecting-rods",
            "Connecting rods",
            "Made for their crank, as long as lets the pistons reach the deck. Forged rods \
             take more pull at high rpm and more push under boost",
            Readout::RodLength,
            "Cast",
            vec![part("Cast", &[]), part("Forged", &FORGED_RODS_EFFECTS)],
        ),
        slot(
            "head-gasket",
            "Head gasket",
            "Seals the cylinder pressure: boost and knock lift a weak one",
            Readout::HeadGasket,
            "Stock",
            vec![
                stock(),
                part("Multi-layer steel, head studs", &[set(HeadGasket, 180e5)]),
            ],
        ),
        slot(
            "camshafts",
            "Camshafts",
            "Longer duration and more lift breathe better high up, worse low down and at \
             idle (more lift needs stiffer valve springs). A switching cam has a mild and a \
             wild profile, and needs an ECU to switch between them",
            Readout::Cams,
            "Stock",
            vec![
                stock(),
                part("Sport", &[Effect::Regrind(regrind(16.0, -2.0, 1.105))]),
                part("Race", &[Effect::Regrind(regrind(36.0, -4.0, 1.21))]),
                part(
                    "Switching",
                    &[Effect::Switching {
                        mild: regrind(-4.0, 2.0, 0.947),
                        wild: regrind(24.0, -2.0, 1.158),
                        wilder: regrind(12.0, -1.0, 1.06),
                    }],
                ),
            ],
        ),
        slot(
            "valve-springs",
            "Valve springs",
            "Stiffer springs keep the valves on the cams to higher rpm (where they'd float \
             and could meet the pistons), at a little more friction",
            Readout::ValveFloat,
            "Stock",
            vec![
                stock(),
                part("Uprated", &springs(1.33, 1.4, 1.0)),
                part("Race, titanium retainers", &springs(1.56, 1.7, 0.85)),
            ],
        ),
        slot(
            "cam-phasers",
            "Cam phasers",
            "Turn the cams against the crank while running: more overlap and earlier \
             intake closing where they help",
            Readout::Phasers,
            "Stock",
            vec![
                stock(),
                part("Intake", &[at_least(IntakePhasing, 40.0)]),
                part(
                    "Intake and exhaust",
                    &[
                        at_least(IntakePhasing, 40.0),
                        at_least(ExhaustPhasing, 30.0),
                    ],
                ),
            ],
        ),
        slot(
            "intake-manifold",
            "Intake manifold",
            "Runner length tunes the intake: long runners fill best low, short ones high",
            Readout::Runners,
            "Stock",
            vec![
                stock(),
                part("Long runners", &[times(RunnerLength, 1.43, 0.01)]),
                part("Short runners", &[times(RunnerLength, 0.63, 0.01)]),
                // (Made for each engine family: the Roots blower on it is the plenum.)
                part("Blower manifold", &[]),
            ],
        ),
        slot(
            "air-filter",
            "Air filter",
            "Less restriction ahead of the throttle (or the compressor)",
            Readout::Nothing,
            "Stock",
            vec![
                stock(),
                part("Sport panel", &[times(FilterArea, 1.28, 0.0)]),
                part("Open cone", &[times(FilterArea, 1.8, 0.0)]),
            ],
        ),
        slot(
            "throttle-body",
            "Throttle body",
            "A bigger throttle flows more when wide open, and is touchier part-open",
            Readout::Throttle,
            "Stock",
            vec![
                stock(),
                part("Bigger", &[times(ThrottleDiameter, 1.09, 1e-3)]),
                part("Biggest", &[times(ThrottleDiameter, 1.18, 1e-3)]),
            ],
        ),
        Slot {
            mounted: true,
            ..slot(
                "turbo",
                TURBO_SLOT,
                "Named by its compressor wheel: a small turbo spools early; a big one can \
                 hold more boost at high rpm. A turbo is the same on any engine, on a turbo \
                 manifold's mounts (the same on each)",
                Readout::Nothing,
                "None",
                turbos(),
            )
        },
        slot(
            "supercharger",
            SUPERCHARGER_SLOT,
            "A centrifugal supercharger on the block, belt-driven: its boost rises with \
             the revs. Not with a turbo or a Roots blower",
            Readout::Nothing,
            "None",
            vec![
                part("None", &[]),
                part(
                    CENTRIFUGAL,
                    &[Effect::Supercharger(SuperchargerKit {
                        roots: false,
                        displacement: 0.0,
                        leak: 0.0,
                        impeller: 0.05,
                        ratio: 17.0,
                        drag: [1.5, 0.4],
                    })],
                ),
            ],
        ),
        Slot {
            needs: Needs::Compressor,
            ..slot(
                "intercooler",
                "Intercooler",
                "Cools the charge after the compressor (only with a turbo or a \
                 supercharger): a bigger one cools more and holds the boost better, but \
                 needs more room in the car's nose",
                Readout::Nothing,
                "None",
                std::iter::once(part("None", &[]))
                    .chain(INTERCOOLERS.iter().map(|&(name, effectiveness, area)| {
                        part(
                            name,
                            &[Effect::Intercooler(Intercooler {
                                effectiveness,
                                area,
                            })],
                        )
                    }))
                    .collect(),
            )
        },
        slot(
            "catalyst",
            "Catalyst",
            "The catalytic converter's restriction",
            Readout::Nothing,
            "Stock",
            vec![
                stock(),
                part("High-flow", &[times(CatArea, 1.5, 0.0)]),
                part("None", &[Effect::Remove(CatArea)]),
            ],
        ),
        slot(
            "silencer",
            "Silencer",
            "The silencer's restriction",
            Readout::Nothing,
            "Stock",
            vec![
                stock(),
                part("Sport", &[times(SilencerArea, 1.5, 0.0)]),
                part("None (straight pipe)", &[Effect::Remove(SilencerArea)]),
            ],
        ),
        slot(
            "exhaust-pipe",
            "Exhaust pipe",
            "Pipe diameter after the manifold",
            Readout::Pipe,
            "Stock",
            vec![stock(), part("Big bore", &[times(PipeArea, 1.37, 0.0)])],
        ),
        slot(
            "radiator",
            "Radiator",
            "How much heat the cooling system can get rid of: a bigger one more, but it \
             needs more room in the car's nose",
            Readout::Nothing,
            "Small",
            (RADIATORS.iter())
                .map(|&(name, area, effectiveness)| {
                    part(
                        name,
                        &[
                            set(RadiatorArea, area),
                            set(RadiatorEffectiveness, effectiveness),
                        ],
                    )
                })
                .collect(),
        ),
        slot(
            "flywheel",
            "Flywheel",
            "A lighter flywheel revs up and down quicker",
            Readout::Flywheel,
            "Stock",
            vec![
                stock(),
                part(
                    "Lightweight",
                    &[Effect::Change {
                        field: Inertia,
                        change: Change::Over(1.5),
                        step: 0.01,
                    }],
                ),
            ],
        ),
        slot(
            "porting",
            "Porting",
            "Ported throats and smoother ports flow more air at high rpm, bigger valves more \
             still; the air comes in slower, so less torque low down",
            Readout::FlowBench,
            "Stock",
            vec![
                stock(),
                part(
                    "Ported",
                    &[Effect::Porting(Porting {
                        throat: 0.03,
                        area: 1.0,
                        short_turn: 1.3,
                        valves: 1.0,
                        finish: Finish::Ported,
                    })],
                ),
                part(
                    "Race, big valves",
                    &[Effect::Porting(Porting {
                        throat: 0.04,
                        area: 1.15,
                        short_turn: 1.4,
                        valves: 1.05,
                        finish: Finish::Polished,
                    })],
                ),
            ],
        ),
        slot(
            "lambda-sensor",
            "Lambda sensor",
            "What the ECU knows of the mixture: a narrowband sensor only says rich or lean \
             of the ideal, which is enough to hold it there at part load; a wideband one \
             reads it, so an ECU that can use it holds any target at part throttle",
            Readout::Nothing,
            "Narrowband",
            vec![
                part("Narrowband", &[]),
                part("Wideband", &[Effect::Wideband]),
            ],
        ),
        Slot {
            needs: Needs::Turbo,
            ..slot(
                "diverter-valve",
                "Diverter valve",
                "Lets the boost out when the throttle shuts on it (only with a turbo): a \
                 recirculating one back to the compressor's inlet with a quiet whoosh, a \
                 vented blow-off valve to the open air with a loud hiss",
                Readout::Nothing,
                "Recirculating",
                vec![
                    part("Recirculating", &[]),
                    part("Vented blow-off", &[Effect::Vented]),
                    // No valve: none on an engine without a turbo, or a turbo fitted alone.
                    part("None", &[Effect::Remove(DiverterArea)]),
                ],
            )
        },
        slot(
            "injectors",
            "Injectors",
            "The fuel injectors, a set for all cylinders: each flows so much held open \
             (cc/min) and takes so long to open (dead time). Past a whole cycle open they \
             can't give more, and the engine runs lean. The ECU works its pulses out from \
             the injectors it's told of: a stock ECU always thinks its engine's factory set \
             is fitted, a programmable one is told in its tune",
            Readout::Injectors,
            "None",
            injectors(),
        ),
        slot(
            "knock-sensor",
            "Knock sensor",
            "A piezo sensor on the block that hears the engine knock, so an ECU that can \
             read it pulls the spark back until it stops. It hears only knock louder than \
             the engine's own clatter, which grows with the revs",
            Readout::Nothing,
            "None",
            vec![part("None", &[]), part("Piezo", &[Effect::KnockSensor])],
        ),
        slot(
            "roots-blower",
            ROOTS,
            "A Roots blower made for its engine family, on the family's blower manifold in \
             place of the plenum: it boosts from idle, takes power off the crank and heats \
             the charge, and sticks up through a bonnet with a cut-out. Not with a turbo or \
             another supercharger",
            Readout::Nothing,
            "None",
            vec![
                part("None", &[]),
                part(
                    ROOTS,
                    &[Effect::Supercharger(SuperchargerKit {
                        roots: true,
                        displacement: 0.9e-3,
                        leak: 3e-5,
                        impeller: 0.05,
                        ratio: 1.5,
                        drag: [3.0, 0.8],
                    })],
                ),
            ],
        ),
        slot(
            "egt-probe",
            "EGT probe",
            "A thermocouple where the exhaust leaves the manifold, at the turbine's inlet or \
             the headers' collector: it reads the gas's temperature a moment late. A gauge \
             can show it, the ECU logs it, and an ECU that reads it (a programmable one, or \
             a turbo engine's own) richens and then trims the boost when the turbine gets \
             too hot",
            Readout::Nothing,
            "None",
            vec![part("None", &[]), part("Thermocouple", &[Effect::EgtProbe])],
        ),
    ];
    let places = slots.iter().map(|slot| slot.role.as_str()).enumerate();
    assert!(places.eq(PLACES), "a slot isn't where its constant says");
    slots
}
