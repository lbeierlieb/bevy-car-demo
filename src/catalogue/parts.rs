//! The built-in catalogue's engine parts and tire compounds.

use super::{CENTRIFUGAL, ROOTS, SUPERCHARGER_SLOT, TURBO_SLOT, TireCompound};
use crate::physics::engine::hardware::{Injectors, Intercooler};
use crate::physics::engine::parts::{
    Change, Effect, Field, Needs, Part, Porting, Readout, Regrind, Slot, SuperchargerKit, TurboKit,
};
use crate::physics::engine::ports::Finish;
use crate::physics::tire::{CLASSIC, COMPOUNDS, RACE, SPORT, STREET, TOURING};

pub const PISTONS: usize = 0;
/// The turbos' slot (they go on the exhaust manifold's mounts) and the superchargers'.
pub const TURBO: usize = 11;
pub const SUPERCHARGER: usize = 12;
/// The diverter valve's slot: it only matters with a turbo.
pub use super::DIVERTER;
/// The intercooler's slot: it only matters with a turbo or a supercharger.
pub use super::INTERCOOLER;
/// The "None" parts of the intercooler's and the diverter valve's slots.
pub const NO_INTERCOOLER: usize = 2;
pub const NO_DIVERTER: usize = 2;
/// The injectors' slot (on the intake manifold).
pub const INJECTORS: usize = 22;
/// The knock sensor's slot (on the block).
pub const KNOCK_SENSOR: usize = 23;
/// How many slots there are.
pub const SLOTS: usize = 24;

/// The factory versions with a knock sensor (their stock ECUs do knock control): the K
/// family, the D and H families and the B16R. The 8-valve B series, the R80 and the
/// carburetted F47 have none.
pub const KNOCK_SENSED: [&str; 7] = ["B16R", "K20", "K20R", "K24", "K20S", "D23T", "H50"];

/// Every factory version's injectors (`injectors.<code>`), by its code: their flow
/// (cc/min), each sized so the factory engine flat out holds them open about 80 % of the
/// time where it burns the most fuel. The carburetted F47 has none.
pub const FACTORY_INJECTORS: [(&str, f32); 11] = [
    ("B16", 138.0),
    ("B20", 166.0),
    ("B16R", 261.0),
    ("R80", 284.0),
    ("K20", 242.0),
    ("K20R", 311.0),
    ("K24", 259.0),
    ("D23T", 625.0),
    ("H50", 345.0),
    ("K20S", 520.0),
    ("N16", 188.0),
];
/// The factory injectors' dead time (s).
pub const FACTORY_DEAD_TIME: f32 = 0.9e-3;
/// The sets tuning shops sell: flow (cc/min) and dead time (s), which grows a little
/// with the size.
pub const SHOP_INJECTORS: [(f32, f32); 7] = [
    (240.0, 0.9e-3),
    (310.0, 0.95e-3),
    (440.0, 1.0e-3),
    (550.0, 1.05e-3),
    (750.0, 1.1e-3),
    (1000.0, 1.15e-3),
    (1300.0, 1.2e-3),
];

/// The injectors' parts: none (stock, standing for none fitted), then each factory set
/// named by its engine's code, then the shops' named by their flow ("440 cc/min").
fn injectors() -> Vec<Part> {
    let set = |name: String, flow, dead| Part {
        name,
        effects: vec![Effect::Injectors(Injectors { flow, dead })],
    };
    let factory = (FACTORY_INJECTORS.iter())
        .map(|&(code, flow)| set(code.to_string(), flow, FACTORY_DEAD_TIME));
    let shops =
        (SHOP_INJECTORS.iter()).map(|&(flow, dead)| set(format!("{flow:.0} cc/min"), flow, dead));
    std::iter::once(part("None", &[]))
        .chain(factory)
        .chain(shops)
        .collect()
}

/// The place in the injectors' slot of the part named `name` (an engine's code for its
/// factory set, "440 cc/min" for a shop's), or 0 (none) if there's no such part.
pub fn injectors_part(name: &str) -> usize {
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

fn slot(name: &str, about: &str, readout: Readout, parts: Vec<Part>) -> Slot {
    Slot {
        name: name.into(),
        about: about.into(),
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

const FORGED_RODS: [Effect; 2] = [
    times(Field::RodStrength, 1.4, 100.0),
    times(Field::RodMass, 0.917, 1e-3),
];

const fn turbo(
    compressor: f32,
    turbine: f32,
    turbine_area: f32,
    inertia: f32,
    wastegate: f32,
) -> Effect {
    Effect::Turbo(TurboKit {
        compressor,
        turbine,
        turbine_area,
        inertia,
        wastegate,
    })
}

pub fn slots() -> Vec<Slot> {
    use Field::*;
    let slots = vec![
        slot(
            "Pistons",
            "Compression ratio: more is more efficient, but knocks earlier",
            Readout::Compression,
            vec![
                stock(),
                part("Low compression", &[compression(-1.7)]),
                part("High compression", &[compression(1.0)]),
                part("Race", &[compression(2.0)]),
            ],
        ),
        slot(
            "Crankshaft",
            "Stroke: a longer one makes a bigger engine; the pistons move faster, so it \
             revs less",
            Readout::Crank,
            vec![
                stock(),
                part("Short stroke", &[times(Stroke, 0.93, 1e-4)]),
                part("Stroker", &[times(Stroke, 1.07, 1e-4)]),
            ],
        ),
        slot(
            "Connecting rods",
            "Longer rods keep the piston near top dead centre longer, with less friction",
            Readout::RodLength,
            vec![
                stock(),
                part("Short", &[times(RodLength, 0.95, 1e-3)]),
                part("Long", &[times(RodLength, 1.05, 1e-3)]),
            ],
        ),
        slot(
            "Internals",
            "Forged rods take more pull at high rpm and more push under boost; forged \
             pistons are lighter (easing the rods), take more knock and a higher piston \
             speed",
            Readout::Nothing,
            vec![
                part("Stock (cast)", &[]),
                part("Forged rods", &FORGED_RODS),
                part(
                    "Forged rods and pistons",
                    &[
                        FORGED_RODS[0],
                        FORGED_RODS[1],
                        times(PistonMass, 0.857, 1e-3),
                        set(PistonToughness, 2.0),
                        set(PistonSpeed, FORGED_PISTON_SPEED),
                    ],
                ),
            ],
        ),
        slot(
            "Head gasket",
            "Seals the cylinder pressure: boost and knock lift a weak one",
            Readout::HeadGasket,
            vec![
                stock(),
                part("Multi-layer steel, head studs", &[set(HeadGasket, 180e5)]),
            ],
        ),
        slot(
            "Camshafts",
            "Longer duration and more lift breathe better high up, worse low down and at \
             idle (more lift needs stiffer valve springs). A switching cam has a mild and a \
             wild profile, and needs an ECU to switch between them",
            Readout::Cams,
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
            "Valve springs",
            "Stiffer springs keep the valves on the cams to higher rpm (where they'd float \
             and could meet the pistons), at a little more friction",
            Readout::ValveFloat,
            vec![
                stock(),
                part("Uprated", &springs(1.33, 1.4, 1.0)),
                part("Race, titanium retainers", &springs(1.56, 1.7, 0.85)),
            ],
        ),
        slot(
            "Cam phasers",
            "Turn the cams against the crank while running: more overlap and earlier \
             intake closing where they help",
            Readout::Phasers,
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
            "Intake manifold",
            "Runner length tunes the intake: long runners fill best low, short ones high",
            Readout::Runners,
            vec![
                stock(),
                part("Long runners", &[times(RunnerLength, 1.43, 0.01)]),
                part("Short runners", &[times(RunnerLength, 0.63, 0.01)]),
            ],
        ),
        slot(
            "Air filter",
            "Less restriction ahead of the throttle (or the compressor)",
            Readout::Nothing,
            vec![
                stock(),
                part("Sport panel", &[times(FilterArea, 1.28, 0.0)]),
                part("Open cone", &[times(FilterArea, 1.8, 0.0)]),
            ],
        ),
        slot(
            "Throttle body",
            "A bigger throttle flows more when wide open, and is touchier part-open",
            Readout::Throttle,
            vec![
                stock(),
                part("Bigger", &[times(ThrottleDiameter, 1.09, 1e-3)]),
                part("Biggest", &[times(ThrottleDiameter, 1.18, 1e-3)]),
            ],
        ),
        Slot {
            mounted: true,
            ..slot(
                TURBO_SLOT,
                "A small turbo spools early; a big one can hold more boost at high rpm. \
                 Turbos go on a turbo manifold's mounts, the same on each",
                Readout::Nothing,
                vec![
                    part("None", &[]),
                    part("Small", &[turbo(0.044, 0.048, 4.5e-4, 1.6e-5, 6e-4)]),
                    part("Medium", &[turbo(0.05, 0.054, 6e-4, 2.5e-5, 3e-4)]),
                    part("Large", &[turbo(0.058, 0.062, 8e-4, 4.2e-5, 3e-4)]),
                ],
            )
        },
        slot(
            SUPERCHARGER_SLOT,
            "A Roots blower boosts from idle, takes power off the crank and heats the \
             charge (it sticks up through a bonnet with a cut-out); a centrifugal \
             supercharger's boost rises with the revs. Not with a turbo",
            Readout::Nothing,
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
                "Intercooler",
                "Cools the charge after the compressor (only with a turbo or a \
                 supercharger; a turbo kit comes with one, a supercharger without)",
                Readout::Nothing,
                vec![
                    stock(),
                    part(
                        "Large",
                        &[Effect::Intercooler(Intercooler {
                            effectiveness: 0.8,
                            area: 4.5e-3,
                        })],
                    ),
                    part("None", &[Effect::Remove(IntercoolerArea)]),
                ],
            )
        },
        slot(
            "Catalyst",
            "The catalytic converter's restriction",
            Readout::Nothing,
            vec![
                stock(),
                part("High-flow", &[times(CatArea, 1.5, 0.0)]),
                part("None", &[Effect::Remove(CatArea)]),
            ],
        ),
        slot(
            "Silencer",
            "The silencer's restriction",
            Readout::Nothing,
            vec![
                stock(),
                part("Sport", &[times(SilencerArea, 1.5, 0.0)]),
                part("None (straight pipe)", &[Effect::Remove(SilencerArea)]),
            ],
        ),
        slot(
            "Exhaust pipe",
            "Pipe diameter after the manifold",
            Readout::Pipe,
            vec![stock(), part("Big bore", &[times(PipeArea, 1.37, 0.0)])],
        ),
        slot(
            "Radiator",
            "How much heat the cooling system can get rid of",
            Readout::Nothing,
            vec![
                stock(),
                part(
                    "Race",
                    &[
                        times(RadiatorArea, 4.0 / 3.0, 0.0),
                        set(RadiatorEffectiveness, 0.7),
                    ],
                ),
            ],
        ),
        slot(
            "Flywheel",
            "A lighter flywheel revs up and down quicker",
            Readout::Flywheel,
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
            "Porting",
            "Ported throats and smoother ports flow more air at high rpm, bigger valves more \
             still; the air comes in slower, so less torque low down",
            Readout::FlowBench,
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
            "Lambda sensor",
            "What the ECU knows of the mixture: a narrowband sensor only says rich or lean \
             of the ideal, which is enough to hold it there at part load; a wideband one \
             reads it, so an ECU that can use it holds any target at part throttle",
            Readout::Nothing,
            vec![
                part("Narrowband", &[]),
                part("Wideband", &[Effect::Wideband]),
            ],
        ),
        Slot {
            needs: Needs::Turbo,
            ..slot(
                "Diverter valve",
                "Lets the boost out when the throttle shuts on it (only with a turbo): a \
                 recirculating one back to the compressor's inlet with a quiet whoosh, a \
                 vented blow-off valve to the open air with a loud hiss",
                Readout::Nothing,
                vec![
                    part("Recirculating", &[]),
                    part("Vented blow-off", &[Effect::Vented]),
                    // No valve: none on an engine without a turbo, or a turbo fitted alone.
                    part("None", &[Effect::Remove(DiverterArea)]),
                ],
            )
        },
        slot(
            "Injectors",
            "The fuel injectors, a set for all cylinders: each flows so much held open \
             (cc/min) and takes so long to open (dead time). Past a whole cycle open they \
             can't give more, and the engine runs lean. The ECU works its pulses out from \
             the injectors it's told of: a stock ECU always thinks its engine's factory set \
             is fitted, a programmable one is told in its tune",
            Readout::Injectors,
            injectors(),
        ),
        slot(
            "Knock sensor",
            "A piezo sensor on the block that hears the engine knock, so an ECU that can \
             read it pulls the spark back until it stops. It hears only knock louder than \
             the engine's own clatter, which grows with the revs",
            Readout::Nothing,
            vec![part("None", &[]), part("Piezo", &[Effect::KnockSensor])],
        ),
    ];
    debug_assert_eq!(slots.len(), SLOTS);
    slots
}
