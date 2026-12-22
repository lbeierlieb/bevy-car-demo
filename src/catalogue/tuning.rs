//! Engine parts made for tests, which the factory doesn't fit: what a part can do to an engine
//! (`physics::engine::parts::Effect`) beyond the catalogue's own files. Most change what the
//! factory builds the engine with (more compression, a regrind, a stroker), so one goes on any
//! engine; each slot's list starts with a "Stock" that changes nothing. The catalogue with them is
//! `with_every_variant`; what's a product of its own (another manifold, a programmable ECU) is a
//! file in `testdata/parts`.

use super::files::Contents;
use super::items::{Def, crank_mount, in_engine, moves_overhead_cams, on, rods_mount};
use super::parts::*;
use super::{Catalogue, ROOTS};
use crate::items::{Does, Kind, OVERHEAD_CAMS, PartDef, Wear, pistons_for};
use crate::maths;
use crate::physics::engine::hardware::{
    Compressor, Diverter, Injectors, Intercooler, Turbine, Turbo, Wastegate,
};
use crate::physics::engine::parts::{
    Change, Effect, Field, Part, Parts, Porting, Regrind, Slot, SuperchargerKit,
};
use crate::physics::engine::ports::Finish;

/// The pistons' parts are the cast ones (stock, low and high compression), race (forged
/// only), then the forged stock, low and high compression ones: each of the first four's
/// forged one, by its place.
pub const FORGED_PISTONS: [usize; 4] = [4, 5, 6, 3];
/// The forged pistons for an engine on the `pistons` (by their place): its factory's cast ones'
/// are the forged stock ones.
pub fn forged(pistons: usize) -> usize {
    (FORGED_PISTONS.get(pistons).copied()).unwrap_or(FORGED_PISTONS[0])
}
/// The connecting rods' parts are cast and forged.
pub const FORGED_RODS: usize = 1;
/// The "None" parts of the intercooler's and the diverter valve's slots.
pub const NO_INTERCOOLER: usize = 0;
pub const NO_DIVERTER: usize = 2;
/// The intake manifold a Roots blower sits on (each family's own), in its slot.
pub const BLOWER_MANIFOLD: usize = 3;

/// Intercoolers, the smallest first: name, effectiveness and flow area (m²). Each is in the
/// slot after "None".
const INTERCOOLERS: [(&str, f32, f32); 4] = [
    ("Small", 0.7, 2.5e-3),
    ("Medium", 0.75, 3.5e-3),
    ("Large", 0.8, 5e-3),
    ("Very large", 0.85, 7e-3),
];
/// The large intercooler's place in its slot: the D23T's and the K20S's.
pub const LARGE_INTERCOOLER: usize = 3;

/// Radiators, the smallest first: name, frontal area (m²) and effectiveness.
const RADIATORS: [(&str, f32, f32); 8] = [
    ("Small", 0.24, 0.6),
    ("Medium", 0.30, 0.6),
    ("Large", 0.36, 0.6),
    ("Race", 0.48, 0.7),
    ("Extra large", 0.75, 0.6),
    ("Race, extra large", 1.0, 0.7),
    ("Huge", 1.2, 0.6),
    ("Race, huge", 1.6, 0.7),
];

/// Sets of injectors: flow (cc/min) and dead time (s),
/// which grows a little with the size.
const INJECTOR_SETS: [(f32, f32); 14] = [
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

/// The injectors' parts: none, then each set named by its flow ("440 cc/min").
fn injectors() -> Vec<Part> {
    let set = |&(flow, dead): &(f32, f32)| {
        let injectors = Effect::Injectors(Injectors { flow, dead });
        part(&injectors_name(flow), &[injectors])
    };
    std::iter::once(part("None", &[]))
        .chain(INJECTOR_SETS.iter().map(set))
        .collect()
}

/// The name of the set of injectors flowing `flow` (cc/min): "440 cc/min".
fn injectors_name(flow: f32) -> String {
    format!("{flow:.0} cc/min")
}

/// The place in the injectors' slot of the part named `name` ("440 cc/min"), or of the set the
/// factory engine with the code `name` comes with, or 0 (none) if there's neither.
pub fn injectors_part(name: &str) -> usize {
    if let Some(engine) = Parts::factory(name) {
        return engine.chosen[INJECTORS];
    }
    (injectors().iter())
        .position(|part| part.name == name)
        .unwrap_or(0)
}

fn part(name: &str, effects: &[Effect]) -> Part {
    Part {
        id: String::new(),
        name: name.into(),
        effects: effects.to_vec(),
    }
}

fn stock() -> Part {
    part("Stock", &[])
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

/// The turbos' sizes: each flows √2 times the one before; the second is the B16T's
/// (`Parts::turbo`), the third the D23T's.
const TURBO_SIZES: [f32; 6] = [0.566, 0.8, 1.131, 1.6, 2.263, 3.2];

/// What a turbo's compressor and turbine gain in efficiency per doubling of its size.
const SCALE_EFFICIENCY: f32 = 0.02;

/// A 2-litre engine's turbo made `size` times as big (flow areas with it, so wheel diameters
/// with its root): how the catalogue's were sized.
pub fn turbo(size: f32) -> Turbo {
    use super::files::{
        COMPRESSOR_CHOKE, COMPRESSOR_HEAD, DIVERTER_OPENS, DIVERTER_SPAN, WASTEGATE_SPAN,
    };
    let wheel = size.sqrt();
    // Bigger wheels are a little more efficient (tip clearances and the blades' edges count
    // less), smaller ones less.
    let scale = (SCALE_EFFICIENCY * maths::log2(size)).clamp(-0.05, 0.05);
    Turbo {
        compressor: Compressor {
            diameter: 0.05 * wheel,
            head: COMPRESSOR_HEAD,
            choke: COMPRESSOR_CHOKE,
            efficiency: 0.75 + scale,
        },
        turbine: Turbine {
            diameter: 0.054 * wheel,
            area: 6e-4 * size,
            efficiency: 0.7 + scale,
        },
        inertia: 2.5e-5 * maths::powi(wheel, 5),
        wastegate: Wastegate {
            area: 3e-4 * size,
            spring: 0.6e5,
            span: WASTEGATE_SPAN,
        },
        diverter: Some(Diverter {
            area: 5e-4 * size,
            opens: DIVERTER_OPENS,
            span: DIVERTER_SPAN,
            vents: false,
        }),
    }
}

/// The turbos' parts: none, then each size named by its compressor wheel's diameter ("53
/// mm").
fn turbos() -> Vec<Part> {
    let sized = |&size: &f32| {
        let name = format!("{:.0} mm", 50.0 * size.sqrt());
        part(&name, &[Effect::Turbo(turbo(size))])
    };
    std::iter::once(part("None", &[]))
        .chain(TURBO_SIZES.iter().map(sized))
        .collect()
}

/// The tests' parts of each slot, by its constant.
fn lists() -> Vec<(usize, Vec<Part>)> {
    use Field::*;
    vec![
        (
            PISTONS,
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
        (
            CRANKSHAFT,
            vec![
                stock(),
                part("Short stroke", &[times(Stroke, 0.93, 1e-4)]),
                part("Stroker", &[times(Stroke, 1.07, 1e-4)]),
            ],
        ),
        (
            CONNECTING_RODS,
            vec![part("Cast", &[]), part("Forged", &FORGED_RODS_EFFECTS)],
        ),
        (
            HEAD_GASKET,
            vec![
                stock(),
                part("Multi-layer steel, head studs", &[set(HeadGasket, 180e5)]),
            ],
        ),
        (
            CAMSHAFTS,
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
        (
            VALVE_SPRINGS,
            vec![
                stock(),
                part("Uprated", &springs(1.33, 1.4, 1.0)),
                part("Race, titanium retainers", &springs(1.56, 1.7, 0.85)),
            ],
        ),
        (
            CAM_PHASERS,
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
        (
            INTAKE_MANIFOLD,
            vec![
                stock(),
                part("Long runners", &[times(RunnerLength, 1.43, 0.01)]),
                part("Short runners", &[times(RunnerLength, 0.63, 0.01)]),
                // (Made for each engine family: the Roots blower on it is the plenum.)
                part("Blower manifold", &[]),
            ],
        ),
        (
            AIR_FILTER,
            vec![
                stock(),
                part("Sport panel", &[times(FilterArea, 1.28, 0.0)]),
                part("Open cone", &[times(FilterArea, 1.8, 0.0)]),
            ],
        ),
        (
            THROTTLE_BODY,
            vec![
                stock(),
                part("Bigger", &[times(ThrottleDiameter, 1.09, 1e-3)]),
                part("Biggest", &[times(ThrottleDiameter, 1.18, 1e-3)]),
            ],
        ),
        (TURBO, turbos()),
        (
            SUPERCHARGER,
            vec![
                part("None", &[]),
                part(
                    "Centrifugal supercharger",
                    &[Effect::Supercharger(SuperchargerKit {
                        roots: false,
                        displacement: 0.0,
                        leak: 0.0,
                        impeller: 0.05,
                        ratio: 17.0,
                        drag: [1.5, 0.4],
                        size: None,
                    })],
                ),
            ],
        ),
        (
            INTERCOOLER,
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
        ),
        (
            CATALYST,
            vec![
                stock(),
                part("High-flow", &[times(CatArea, 1.5, 0.0)]),
                part("None", &[Effect::Remove(CatArea)]),
            ],
        ),
        (
            SILENCER,
            vec![
                stock(),
                part("Sport", &[times(SilencerArea, 1.5, 0.0)]),
                part("None (straight pipe)", &[Effect::Remove(SilencerArea)]),
            ],
        ),
        (
            EXHAUST_PIPE,
            vec![stock(), part("Big bore", &[times(PipeArea, 1.37, 0.0)])],
        ),
        (
            RADIATOR,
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
        (
            FLYWHEEL,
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
        (
            PORTING,
            vec![
                part("As cast", &[]),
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
        (
            LAMBDA_SENSOR,
            vec![
                part("Narrowband", &[]),
                part("Wideband", &[Effect::Wideband]),
            ],
        ),
        (
            DIVERTER,
            vec![
                part("Recirculating", &[]),
                part("Vented blow-off", &[Effect::Vented]),
                // No valve: none on an engine without a turbo, or a turbo fitted alone.
                part("None", &[Effect::Remove(DiverterArea)]),
            ],
        ),
        (INJECTORS, injectors()),
        (
            KNOCK_SENSOR,
            vec![part("None", &[]), part("Piezo", &[Effect::KnockSensor])],
        ),
        (
            ROOTS_BLOWER,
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
                        size: None,
                    })],
                ),
            ],
        ),
        (
            EGT_PROBE,
            vec![part("None", &[]), part("Thermocouple", &[Effect::EgtProbe])],
        ),
    ]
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

/// The engine slots with the tests' parts first, in their lists' order (so the constants above
/// and the tests name them by place), then the files' (`made`, by slot). Where a file has
/// one of them (a turbo, a radiator, "None"), it's the file's.
pub fn slots(made: Vec<Vec<Part>>) -> Vec<Slot> {
    let mut slots = super::parts::slots();
    let mut made = made;
    for (s, parts) in lists() {
        let slot = &mut slots[s];
        slot.parts = (parts.into_iter())
            .map(|part| {
                let id = format!("{}.{}", slot.role, slug(&part.name));
                let file = made[s].iter().position(|made| made.id == id);
                file.map_or(Part { id, ..part }, |file| made[s].remove(file))
            })
            .collect();
        slot.none = slot.parts.iter().position(|part| part.name == "None");
        slot.parts.append(&mut made[s]);
    }
    slots
}

/// Shafts from every gearbox to every car's hubs and axle drives, where `defs` have none: what a
/// swap between the families needs besides its mounts. They stand for shafts made to measure.
pub(super) fn shafts(catalogue: &Catalogue, defs: &[PartDef]) -> Vec<PartDef> {
    use crate::chassis::GearboxKind;
    use crate::physics::shafts::{DriveShafts, PropShaft};
    const TORQUE: f32 = 4000.0; // N·m
    let mut made: Vec<PartDef> = Vec::new();
    let mut add = |kind: Kind, does: Does, mount: &str, end: &str| {
        let goes = |def: &PartDef| {
            let has = match &def.does {
                Does::DriveShafts(shafts) => &shafts.gearbox,
                Does::PropShaft(shaft) => &shaft.gearbox,
                _ => return false,
            };
            has == end && def.mounts.iter().any(|on| on == mount)
        };
        if !defs.iter().chain(&made).any(goes) {
            let (what, name) = match kind {
                Kind::DriveShafts => ("drive-shafts", "Drive shafts made to measure"),
                _ => ("prop-shaft", "Prop shaft made to measure"),
            };
            let id = format!("test.{what}.{mount}.{end}");
            let mut def = super::items::test_part(&id, name, kind, does, Some(mount), 12.0, vec![]);
            def.wear.push(crate::items::Wear::Shaft);
            if kind == Kind::PropShaft {
                def.needs.push(crate::items::TUNNEL.into());
            }
            made.push(def);
        }
    };
    let holders =
        (defs.iter()).filter(|def| matches!(def.kind, Kind::Chassis | Kind::RearSubframe));
    for holder in holders {
        let own = holder.slots.iter().any(|slot| slot.kind == Kind::AxleDrive);
        for (slot, gearbox) in (holder.slots.iter()).flat_map(|slot| {
            catalogue
                .gearboxes
                .iter()
                .map(move |gearbox| (slot, gearbox))
        }) {
            let Some(mount) = &slot.mount else { continue };
            let across = gearbox.kind == GearboxKind::Transverse;
            let front = holder.kind == Kind::Chassis;
            match (slot.kind, &gearbox.drive_shafts, &gearbox.prop_shaft) {
                (Kind::DriveShafts, Some(end), _) if !own && across == front => {
                    let shafts = DriveShafts {
                        torque: TORQUE,
                        gearbox: end.clone(),
                        hub: mount.clone(),
                        diameter: 26.0,
                        joints: [90.0, 100.0],
                        reach: [[50.0, 1500.0]; 2],
                    };
                    add(slot.kind, Does::DriveShafts(shafts), mount, end);
                }
                (Kind::PropShaft, _, Some(end)) => {
                    let shaft = PropShaft {
                        torque: TORQUE,
                        gearbox: end.clone(),
                        axle: mount.clone(),
                        diameter: 65.0,
                        reach: [50.0, 3000.0],
                    };
                    add(slot.kind, Does::PropShaft(shaft), mount, end);
                }
                _ => {}
            }
        }
    }
    made
}

/// The definitions of the tests' parts, but for those a file has (`contents`); the engine's
/// insides are made for each engine.
pub fn defs(catalogue: &Catalogue, contents: &Contents, add: &mut impl FnMut(Def)) {
    insides(catalogue, add);
    for (s, list) in lists() {
        if [PISTONS, CRANKSHAFT, CONNECTING_RODS].contains(&s) {
            continue;
        }
        let slot = &catalogue.slots[s];
        for (p, part) in slot.parts.iter().enumerate().take(list.len()) {
            // ("Stock" changes nothing, and is no part.)
            let filed = contents.ids().iter().any(|(id, _)| *id == part.id);
            if filed || ["Stock", "None"].contains(&part.name.as_str()) {
                continue;
            }
            let kind = if slot.mounted {
                Kind::Turbo
            } else {
                Kind::EnginePart(s)
            };
            let does = Does::EnginePart { slot: s, part: p };
            let name = format!("{} ({})", part.name, slot.name.to_lowercase());
            let (size, mass) = rough_size(s);
            let def = Def::new(&part.id, &name, kind, does, size, mass);
            let in_engine = |s: usize| in_engine(catalogue, s);
            let def = match s {
                // The blower manifold carries the Roots blower.
                INTAKE_MANIFOLD if p == BLOWER_MANIFOLD => def.slots(
                    [THROTTLE_BODY, INJECTORS, ROOTS_BLOWER]
                        .map(in_engine)
                        .into(),
                ),
                INTAKE_MANIFOLD => def.slots([THROTTLE_BODY, INJECTORS].map(in_engine).into()),
                THROTTLE_BODY => def.slots(vec![in_engine(AIR_FILTER)]),
                FLYWHEEL => def.slots(vec![super::items::slot("Clutch", Kind::Clutch, true)]),
                HEAD_GASKET => def.wears(Wear::HeadGasket),
                TURBO => def.wears(Wear::Turbo),
                _ => def,
            };
            add(if moves_overhead_cams(part) {
                def.needs(OVERHEAD_CAMS)
            } else {
                def
            });
        }
    }
}

/// What goes inside each engine's blocks: per stroke its cranks, each with its rods, per bore its
/// pistons, named by the first version's code with it ("pistons.b16.race-forged"); the "Stock"
/// ones are the files'.
fn insides(catalogue: &Catalogue, add: &mut impl FnMut(Def)) {
    let slots = &catalogue.slots;
    let part = |s: usize, p: usize| {
        let part = &slots[s].parts[p];
        (part.name.to_lowercase(), slug(&part.name))
    };
    let does = |slot: usize, part: usize| Does::EnginePart { slot, part };
    let [mut cranks, mut rods, mut pistons] = [0; 3];
    for (s, list) in lists() {
        match s {
            CRANKSHAFT => cranks = list.len(),
            CONNECTING_RODS => rods = list.len(),
            PISTONS => pistons = list.len(),
            _ => {}
        }
    }
    let new = |id: &str, name: &str, s: usize, p: usize| {
        let (size, mass) = rough_size(s);
        Def::new(id, name, Kind::EnginePart(s), does(s, p), size, mass)
    };
    for family in &catalogue.families {
        let cylinders = family.layout.cylinders() as usize;
        let mut seen = Vec::new();
        for version in &family.versions {
            let (code, stroke) = (version.code.to_lowercase(), version.block.stroke);
            if seen.contains(&stroke.to_bits()) {
                continue;
            }
            seen.push(stroke.to_bits());
            for c in 0..cranks {
                let (made, slugged) = part(CRANKSHAFT, c);
                let id = format!("crankshaft.{code}.{slugged}");
                let mount = if c == 0 {
                    rods_mount(&family.id, stroke)
                } else {
                    format!("{id} rods")
                };
                if c != 0 {
                    let name = format!("{} {made} crankshaft", version.code);
                    add(new(&id, &name, CRANKSHAFT, c)
                        .on(&crank_mount(&family.id, stroke))
                        .wears(Wear::Bearings)
                        .for_cylinders(cylinders)
                        .slots(vec![on(in_engine(catalogue, CONNECTING_RODS), &mount)]));
                }
                for r in 0..rods {
                    if (c, r) == (0, 0) {
                        continue;
                    }
                    let (kind, rod) = part(CONNECTING_RODS, r);
                    let id = format!("connecting-rods.{code}.{slugged}.{rod}");
                    let name = format!("{} {kind} connecting rods ({made} crank)", version.code);
                    add(new(&id, &name, CONNECTING_RODS, r)
                        .on(&mount)
                        .wears(Wear::Rods)
                        .for_cylinders(cylinders)
                        .slots(vec![in_engine(catalogue, PISTONS)]));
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
            for p in 1..pistons {
                let (made, slugged) = part(PISTONS, p);
                let name = format!("{} pistons, {made}", version.code);
                add(new(&format!("pistons.{code}.{slugged}"), &name, PISTONS, p)
                    .on(&pistons_for(&family.id, bore))
                    .bored()
                    .wears(Wear::Pistons)
                    .wears(Wear::Scuff)
                    .for_cylinders(cylinders));
            }
        }
    }
}
