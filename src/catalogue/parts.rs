//! The kinds of engine part there are, each a slot of the engine's (`Catalogue::slots`): which
//! the simulation knows and what they're called. The parts themselves are the files'.

use super::{ROOTS, SUPERCHARGER_SLOT, TURBO_SLOT};
use crate::physics::engine::parts::{Effect, Field, Needs, Part, Readout, Slot};

/// The engine's insides: the pistons (on the rods), the crankshaft (in the block), the
/// connecting rods (on the crank) and the head gasket (on the block).
pub const PISTONS: usize = 0;
pub const CRANKSHAFT: usize = 1;
pub const CONNECTING_RODS: usize = 2;
pub const HEAD_GASKET: usize = 3;
/// The head's: the camshafts, the valve springs, the cam phasers and the porting.
pub const CAMSHAFTS: usize = 4;
pub const VALVE_SPRINGS: usize = 5;
pub const CAM_PHASERS: usize = 6;
pub const PORTING: usize = 14;
/// The intake manifold's and the throttle body's slots.
pub const INTAKE_MANIFOLD: usize = 7;
pub use super::THROTTLE_BODY;
/// The turbos' slot (they go on the exhaust manifold's mounts) and the superchargers'.
pub const TURBO: usize = 9;
/// The diverter valve's slot: it only matters with a turbo.
pub use super::DIVERTER;
/// The EGT probe's slot (on the exhaust manifold).
pub use super::EGT_PROBE;
pub use super::SUPERCHARGER;
/// The intercooler's slot: it only matters with a turbo or a supercharger.
pub use super::{FLYWHEEL, INTERCOOLER};
/// The radiator's slot (in the car).
pub use super::{INJECTORS, RADIATOR};
/// The lambda sensor's slot (on the exhaust manifold).
pub const LAMBDA_SENSOR: usize = 15;
/// The injectors' slot (on the intake manifold).
/// The knock sensor's slot (on the block).
pub const KNOCK_SENSOR: usize = 18;
/// The Roots blower's slot (on its family's blower manifold; the catalogue has neither).
pub const ROOTS_BLOWER: usize = 19;
pub use super::{BOOST_CONTROL, DIRECT_INJECTORS, FLEX_SENSOR, HIGH_PRESSURE_PUMP, MAP_SENSOR};
/// Where the slots stand in `slots`, by their roles (checked as they're made): the code
/// names them by the constants above, everything else by their roles.
const PLACES: [(usize, &str); 26] = [
    (PISTONS, "pistons"),
    (CRANKSHAFT, "crankshaft"),
    (CONNECTING_RODS, "connecting-rods"),
    (HEAD_GASKET, "head-gasket"),
    (CAMSHAFTS, "camshafts"),
    (VALVE_SPRINGS, "valve-springs"),
    (CAM_PHASERS, "cam-phasers"),
    (INTAKE_MANIFOLD, "intake-manifold"),
    (THROTTLE_BODY, "throttle-body"),
    (TURBO, "turbo"),
    (SUPERCHARGER, "supercharger"),
    (INTERCOOLER, "intercooler"),
    (RADIATOR, "radiator"),
    (FLYWHEEL, "flywheel"),
    (PORTING, "porting"),
    (LAMBDA_SENSOR, "lambda-sensor"),
    (DIVERTER, "diverter-valve"),
    (INJECTORS, "injectors"),
    (KNOCK_SENSOR, "knock-sensor"),
    (ROOTS_BLOWER, "roots-blower"),
    (EGT_PROBE, "egt-probe"),
    (MAP_SENSOR, "map-sensor"),
    (BOOST_CONTROL, "boost-control"),
    (DIRECT_INJECTORS, "direct-injectors"),
    (HIGH_PRESSURE_PUMP, "high-pressure-pump"),
    (FLEX_SENSOR, "flex-sensor"),
];

/// The slot known as `role`, without parts yet.
fn slot(role: &str, name: &str, about: &str, readout: Readout) -> Slot {
    Slot {
        role: role.into(),
        name: name.into(),
        about: about.into(),
        parts: Vec::new(),
        none: None,
        readout,
        needs: Needs::Nothing,
        mounted: false,
    }
}

/// A slot an engine may do without: it has "None", put in where there's no part.
fn none(role: &str, name: &str, about: &str, readout: Readout) -> Slot {
    Slot {
        parts: vec![Part {
            id: format!("{role}.none"),
            name: "None".into(),
            effects: match role {
                "diverter-valve" => vec![Effect::Remove(Field::DiverterArea)],
                _ => Vec::new(),
            },
        }],
        none: Some(0),
        ..slot(role, name, about, readout)
    }
}

/// Every slot, with no parts but "None".
pub fn slots() -> Vec<Slot> {
    let slots = vec![
        slot(
            "pistons",
            "Pistons",
            "Made for their engine and its bore. Compression ratio: more is more \
             efficient, but knocks earlier. Forged pistons are lighter (easing the \
             rods), take more knock and a higher piston speed",
            Readout::Compression,
        ),
        slot(
            "crankshaft",
            "Crankshaft",
            "Stroke: a longer one makes a bigger engine; the pistons move faster, so it \
             revs less, and its rods are shorter (they pull harder at high rpm)",
            Readout::Crank,
        ),
        slot(
            "connecting-rods",
            "Connecting rods",
            "Made for their crank, as long as lets the pistons reach the deck. Forged \
             rods take more pull at high rpm and more push under boost",
            Readout::RodLength,
        ),
        slot(
            "head-gasket",
            "Head gasket",
            "Seals the cylinder pressure: boost and knock lift a weak one",
            Readout::HeadGasket,
        ),
        slot(
            "camshafts",
            "Camshafts",
            "Longer duration and more lift breathe better high up, worse low down and \
             at idle (more lift needs stiffer valve springs). A switching cam has a \
             mild and a wild profile, and needs an ECU to switch between them",
            Readout::Cams,
        ),
        slot(
            "valve-springs",
            "Valve springs",
            "Stiffer springs keep the valves on the cams to higher rpm (where they'd \
             float and could meet the pistons), at a little more friction",
            Readout::ValveFloat,
        ),
        slot(
            "cam-phasers",
            "Cam phasers",
            "Turn the cams against the crank while running: more overlap and earlier \
             intake closing where they help",
            Readout::Phasers,
        ),
        slot(
            "intake-manifold",
            "Intake manifold",
            "Runner length tunes the intake: long runners fill best low, short ones \
             high",
            Readout::Runners,
        ),
        slot(
            "throttle-body",
            "Throttle body",
            "A bigger throttle flows more when wide open, and is touchier part-open",
            Readout::Throttle,
        ),
        Slot {
            mounted: true,
            ..none(
                "turbo",
                TURBO_SLOT,
                "Named by its compressor wheel: a small turbo spools early; a big one can \
             hold more boost at high rpm. A turbo is the same on any engine, on a turbo \
             manifold's mounts (the same on each)",
                Readout::Nothing,
            )
        },
        none(
            "supercharger",
            SUPERCHARGER_SLOT,
            "A centrifugal supercharger on the block, belt-driven: its boost rises with \
             the revs. Not with a turbo or a Roots blower",
            Readout::Nothing,
        ),
        Slot {
            needs: Needs::Compressor,
            ..none(
                "intercooler",
                "Intercooler",
                "Cools the charge after the compressor (only with a turbo or a \
             supercharger): a bigger one cools more and holds the boost better, but \
             needs more room in the car's nose",
                Readout::Nothing,
            )
        },
        none(
            "radiator",
            "Radiator",
            "Gets rid of the engine's heat, by the air its car's openings let through it: a \
             bigger or thicker core more, but it needs more room in the nose. Its fans draw \
             the air through it standing",
            Readout::Nothing,
        ),
        slot(
            "flywheel",
            "Flywheel",
            "A lighter flywheel revs up and down quicker",
            Readout::Flywheel,
        ),
        slot(
            "porting",
            "Porting",
            "Ported throats and smoother ports flow more air at high rpm, bigger valves \
             more still; the air comes in slower, so less torque low down",
            Readout::FlowBench,
        ),
        slot(
            "lambda-sensor",
            "Lambda sensor",
            "What the ECU knows of the mixture: a narrowband sensor only says rich or \
             lean of the ideal, which is enough to hold it there at part load; a \
             wideband one reads it, so an ECU that can use it holds any target at part \
             throttle",
            Readout::Nothing,
        ),
        Slot {
            needs: Needs::Turbo,
            ..none(
                "diverter-valve",
                "Diverter valve",
                "Lets the boost out when the throttle shuts on it (only with a turbo): a \
             recirculating one back to the compressor's inlet with a quiet whoosh, a \
             vented blow-off valve to the open air with a loud hiss",
                Readout::Nothing,
            )
        },
        none(
            "injectors",
            "Injectors",
            "The fuel injectors, a set for all cylinders: each flows so much held open \
             (cc/min) and takes so long to open (dead time). Past a whole cycle open \
             they can't give more, and the engine runs lean. The ECU works its pulses \
             out from the injectors it's told of: until a dyno tells it of others, it \
             thinks its engine's factory set is fitted",
            Readout::Injectors,
        ),
        none(
            "knock-sensor",
            "Knock sensor",
            "A piezo sensor on the block that hears the engine knock, so an ECU that \
             can read it pulls the spark back until it stops. It hears only knock \
             louder than the engine's own clatter, which grows with the revs",
            Readout::Nothing,
        ),
        none(
            "roots-blower",
            ROOTS,
            "A Roots blower made for its engine family, on the family's blower manifold \
             in place of the plenum: it boosts from idle, takes power off the crank and \
             heats the charge, and sticks up through a bonnet with a cut-out. Not with \
             a turbo or another supercharger",
            Readout::Nothing,
        ),
        none(
            "egt-probe",
            "EGT probe",
            "A thermocouple where the exhaust leaves the manifold, at the turbine's \
             inlet or the headers' collector: it reads the gas's temperature a moment \
             late. A gauge can show it, the ECU logs it, and an ECU that reads it (a \
             programmable one, or a turbo engine's own) richens and then trims the \
             boost when the turbine gets too hot",
            Readout::Nothing,
        ),
        none(
            "map-sensor",
            "Intake pressure sensor",
            "On the engine, with a hose to the intake manifold: the ECU works the fuel and \
             the spark out from the pressure it reads. It reads only so far; with more \
             pressure than that its reading sticks and the engine runs lean. The ECU has to \
             know the sensor's range (a dyno tells it): told of another one, it reads \
             everything wrong. A carburettor needs none",
            Readout::MapSensor,
        ),
        Slot {
            needs: Needs::Turbo,
            ..none(
                "boost-control",
                "Boost control solenoid",
                "A valve in the hose to the wastegate that keeps some of the boost from it, so it \
                 opens later: an ECU that drives it makes more boost than the wastegate's spring \
                 alone, as much as its tune says for the revs and the gear, up to about twice the \
                 spring's. Without such an ECU it does nothing",
                Readout::Nothing,
            )
        },
        none(
            "direct-injectors",
            "Direct injectors",
            "Fuel injectors straight into the cylinders, made for their engine family's heads with \
             bores for them: the fuel cools the charge where it burns, so the engine knocks later \
             and breathes a little more. Their flow is at 100 bar, and goes with the root of the \
             rail's pressure. They only have about a third of each cycle to inject in, so at high \
             revs the time runs out first. The ECU has to drive direct injectors, and to know these",
            Readout::DirectInjectors,
        ),
        none(
            "high-pressure-pump",
            "High-pressure pump",
            "On the cylinder head, worked by a camshaft: it feeds the direct injectors' rail at 100 \
             to 350 bar, from what the pump in the tank brings it. It delivers more the faster the \
             engine turns; asked for more than it has, the rail's pressure falls and the injectors \
             have to stay open for longer",
            Readout::HighPressurePump,
        ),
        none(
            "flex-sensor",
            "Flex fuel sensor",
            "In the fuel line, it reads how much ethanol is in the fuel. An ECU that reads it injects \
             for whatever mix of petrol and E85 is in the tank, and adds the spark and the boost its \
             tune has for E85 as far as there is ethanol. Without such an ECU it does nothing, and \
             without the sensor an ECU takes the fuel for what its tune says: petrol",
            Readout::Nothing,
        ),
    ];
    let places = slots.iter().map(|slot| slot.role.as_str()).enumerate();
    assert!(places.eq(PLACES), "a slot isn't where its constant says");
    slots
}

/// The box a part of the slot `slot` is packed in (m) and its mass (kg), roughly. Only for what has
/// no file: "None" weighs what a part there would, as a shell's mass is worked out with one in
/// every place (`car::hung_masses`).
pub fn rough_size(slot: usize) -> ([f32; 3], f32) {
    match slot {
        PISTONS => ([0.4, 0.3, 0.15], 2.0),
        CRANKSHAFT => ([0.6, 0.2, 0.2], 14.0),
        CONNECTING_RODS => ([0.4, 0.3, 0.15], 3.0),
        HEAD_GASKET => ([0.5, 0.2, 0.02], 0.3),
        CAMSHAFTS => ([0.6, 0.1, 0.1], 4.0),
        VALVE_SPRINGS | CAM_PHASERS => ([0.3, 0.2, 0.1], 1.5),
        INTAKE_MANIFOLD => ([0.5, 0.3, 0.25], 4.0),
        THROTTLE_BODY => ([0.15, 0.15, 0.15], 1.0),
        TURBO | SUPERCHARGER | ROOTS_BLOWER => ([0.35, 0.3, 0.3], 9.0),
        INTERCOOLER => ([0.7, 0.2, 0.1], 5.0),
        DIVERTER => ([0.12, 0.1, 0.1], 0.4),
        RADIATOR => ([0.7, 0.1, 0.45], 6.0),
        FLYWHEEL => ([0.3, 0.3, 0.05], 8.0),
        PORTING => ([0.3, 0.2, 0.1], 0.5),
        LAMBDA_SENSOR => ([0.15, 0.05, 0.05], 0.1),
        INJECTORS => ([0.3, 0.15, 0.1], 0.5),
        DIRECT_INJECTORS => ([0.35, 0.15, 0.1], 0.9),
        HIGH_PRESSURE_PUMP => ([0.14, 0.1, 0.1], 0.8),
        KNOCK_SENSOR => ([0.06, 0.04, 0.04], 0.1),
        EGT_PROBE => ([0.15, 0.03, 0.03], 0.1),
        BOOST_CONTROL => ([0.08, 0.05, 0.05], 0.2),
        MAP_SENSOR => ([0.06, 0.04, 0.04], 0.05),
        FLEX_SENSOR => ([0.09, 0.05, 0.05], 0.2),
        _ => ([0.3, 0.3, 0.3], 3.0),
    }
}
