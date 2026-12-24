//! The catalogue's engines, made of its files (`files::Family`, `files::Block` and the parts made
//! for them): the engine parts by slot, the families with their versions, manifolds and heads,
//! and the ECUs.

use super::files::{self, Contents, EnginePart, Product};
use super::items::{crank_mount, made_for, rods_mount};
use super::parts::{
    BOOST_CONTROL, DIRECT_INJECTORS, DIVERTER, EGT_PROBE, FLEX_SENSOR, HIGH_PRESSURE_PUMP,
    INJECTORS, INTERCOOLER, KNOCK_SENSOR, LAMBDA_SENSOR, MAP_SENSOR, RADIATOR, ROOTS_BLOWER,
    SUPERCHARGER, TURBO,
};
use super::{Catalogue, EcuDef, Shared};
use crate::items::pistons_for;
use crate::physics::engine::ecu::Ecu;
use crate::physics::engine::families::{Family, HeadDef, ManifoldDef, Version};
use crate::physics::engine::hardware::{
    Collector, Cooling, EngineHardware, Exhaust, Intake, Manifold,
};
use crate::physics::engine::maps::EngineMaps;
use crate::physics::engine::parts::{Part, Parts, Preset, Slot};

/// The slots of what's bolted onto an engine, only watches it, or is the car's: `Version::block`
/// is without.
const NOT_IN_THE_BLOCK: [usize; 15] = [
    RADIATOR,
    TURBO,
    SUPERCHARGER,
    INTERCOOLER,
    LAMBDA_SENSOR,
    DIVERTER,
    INJECTORS,
    KNOCK_SENSOR,
    ROOTS_BLOWER,
    EGT_PROBE,
    MAP_SENSOR,
    BOOST_CONTROL,
    DIRECT_INJECTORS,
    HIGH_PRESSURE_PUMP,
    FLEX_SENSOR,
];

/// Calls `$each` with the products of each kind of engine part in `$contents` (and the rest).
macro_rules! each_engine_part {
    ($each:ident(&$contents:expr $(, $rest:expr)*)) => {
        $each(&$contents.crankshafts $(, $rest)*);
        $each(&$contents.connecting_rods $(, $rest)*);
        $each(&$contents.pistons $(, $rest)*);
        $each(&$contents.head_gaskets $(, $rest)*);
        $each(&$contents.camshafts $(, $rest)*);
        $each(&$contents.valve_springs $(, $rest)*);
        $each(&$contents.cam_phasers $(, $rest)*);
        $each(&$contents.portings $(, $rest)*);
        $each(&$contents.intake_manifolds $(, $rest)*);
        $each(&$contents.throttle_bodies $(, $rest)*);
        $each(&$contents.injectors $(, $rest)*);
        $each(&$contents.direct_injectors $(, $rest)*);
        $each(&$contents.high_pressure_pumps $(, $rest)*);
        $each(&$contents.turbos $(, $rest)*);
        $each(&$contents.superchargers $(, $rest)*);
        $each(&$contents.intercoolers $(, $rest)*);
        $each(&$contents.diverter_valves $(, $rest)*);
        $each(&$contents.flywheels $(, $rest)*);
        $each(&$contents.lambda_sensors $(, $rest)*);
        $each(&$contents.knock_sensors $(, $rest)*);
        $each(&$contents.egt_probes $(, $rest)*);
        $each(&$contents.map_sensors $(, $rest)*);
        $each(&$contents.boost_solenoids $(, $rest)*);
        $each(&$contents.flex_sensors $(, $rest)*);
        $each(&$contents.radiators $(, $rest)*);
    };
}
pub(super) use each_engine_part;

/// The engine slots with every part there is a file of. `tuning`: with the parts made for tests
/// first (`tuning::slots`).
pub fn slots(contents: &Contents, tuning: bool) -> Vec<Slot> {
    fn list<K: EnginePart>(products: &[Product<K>], parts: &mut [Vec<Part>]) {
        parts[K::SLOT].extend(products.iter().map(|product| Part {
            id: product.id.clone(),
            name: product.name.clone(),
            effects: product.data.effects(),
        }));
    }
    let mut slots = super::parts::slots();
    let mut parts = vec![Vec::new(); slots.len()];
    each_engine_part!(list(&contents, &mut parts));
    #[cfg(test)]
    if tuning {
        return super::tuning::slots(parts);
    }
    debug_assert!(!tuning, "only tests have them");
    for (slot, parts) in slots.iter_mut().zip(parts) {
        slot.parts.extend(parts);
    }
    slots
}

/// Every engine family of the files, with the versions, manifolds and heads made for it; `slots`
/// has their parts.
pub fn families(contents: &Contents, slots: &[Slot]) -> Result<Vec<Family>, String> {
    let lost = |file: &str, family: &str| {
        let there = contents.families.iter().any(|made| made.id == family);
        (!there).then(|| format!("{file}: there's no engine family {family:?}"))
    };
    let blocks = contents.blocks.iter().map(|b| (&b.file, &b.data.family));
    let heads = contents.heads.iter().map(|h| (&h.file, &h.data.family));
    let manifolds = (contents.exhaust_manifolds.iter()).map(|m| (&m.file, &m.data.family));
    let mounts = contents
        .engine_mounts
        .iter()
        .map(|m| (&m.file, &m.data.family));
    let mut named = blocks.chain(heads).chain(manifolds).chain(mounts);
    if let Some(why) = named.find_map(|(file, family)| lost(file, family)) {
        return Err(why);
    }
    contents
        .families
        .iter()
        .map(|made| family(contents, slots, made))
        .collect()
}

fn family(contents: &Contents, slots: &[Slot], made: &files::Family) -> Result<Family, String> {
    let [length, width, height] = made.size;
    let mut family = Family {
        id: made.id.clone(),
        name: made.name.clone(),
        about: made.about.clone(),
        layout: made.layout,
        length,
        width,
        height,
        mass: made.mass,
        versions: Vec::new(),
        manifolds: (contents.exhaust_manifolds.iter())
            .filter(|manifold| manifold.data.family == made.id)
            .map(manifold)
            .collect(),
        primaries: files::mm(made.primaries),
        heads: (contents.heads.iter())
            .filter(|head| head.data.family == made.id)
            .map(head)
            .collect(),
        bellhousing: made.bellhousing.clone(),
        sizes: made.shape.sizes(),
    };
    for block in contents
        .blocks
        .iter()
        .filter(|block| block.data.family == made.id)
    {
        let twin = |other: &&Product<files::Block>| {
            other.data.code == block.data.code && other.id != block.id
        };
        if let Some(other) = contents.blocks.iter().find(twin) {
            let code = &block.data.code;
            return Err(format!("{}: {} is a {code} too", block.file, other.file));
        }
        let version = version(contents, slots, &family, block);
        family
            .versions
            .push(version.map_err(|why| format!("{}: {why}", block.file))?);
    }
    if family.versions.is_empty() {
        return Err(format!("{}: it has no engine (a Block)", made.file));
    }
    Ok(family)
}

fn manifold(product: &Product<files::ExhaustManifold>) -> ManifoldDef {
    let made = &product.data;
    ManifoldDef {
        id: product.id.clone(),
        name: product.name.clone(),
        manifold: Manifold {
            primary_length: files::mm(made.primaries),
            primary_bore: made.bore,
            collector: if made.turbos {
                Collector::Turbine
            } else {
                Collector::Tuned
            },
            branches: made.branches,
            made: made.made,
        },
        mounts: made.turbos,
        outlet: made.outlet,
        aside: made.aside.unwrap_or(crate::geometry::exhaust::ASIDE),
    }
}

fn head(product: &Product<files::Head>) -> HeadDef {
    let made = &product.data;
    let valves = &made.valves;
    HeadDef {
        id: product.id.clone(),
        name: product.name.clone(),
        bore: files::mm(made.bore),
        valve_mass: valves.mass,
        rocker_ratio: valves.rocker_ratio,
        cam_side_mass: valves.lifter_mass,
        rollers: valves.rollers,
        valvetrain: crate::physics::engine::hardware::ValveLayout {
            drive: valves.cams,
            valves: valves.count,
            intake_diameter: valves.intake,
            exhaust_diameter: valves.exhaust,
        },
        ports: made.ports.cast(),
        direct: made.direct,
    }
}

/// The version of `family` that `product` is: its parts found, each one that goes there.
fn version(
    contents: &Contents,
    slots: &[Slot],
    family: &Family,
    product: &Product<files::Block>,
) -> Result<Version, String> {
    let made = &product.data;
    let picks = made.parts.slots();
    // The mounts there are on this engine: a part made for something names one.
    let (bore, stroke) = (files::mm(made.bore), files::stroke(made.stroke));
    let offered = |mount: &String| {
        let made_to_measure = [
            crank_mount(&family.id, stroke),
            rods_mount(&family.id, stroke),
            pistons_for(&family.id, bore),
        ];
        made_to_measure.contains(mount)
            || (slots.iter()).any(|slot| made_for(&family.id, &slot.name.to_lowercase()) == *mount)
    };
    let mounts = mounts(contents);
    let mut chosen = Vec::new();
    for (s, slot) in slots.iter().enumerate() {
        let what = slot.name.to_lowercase();
        let Some((_, id)) = picks.iter().find(|(place, _)| *place == s) else {
            chosen.push(slot.none.ok_or_else(|| format!("it has no {what}"))?);
            continue;
        };
        let part = (slot.parts.iter().position(|part| part.id == *id))
            .ok_or_else(|| format!("there's no {id} among the parts for its {what}"))?;
        let mount = mounts
            .iter()
            .find(|(part, _)| part == id)
            .and_then(|(_, mount)| mount.as_ref());
        if let Some(mount) = mount.filter(|mount| !offered(mount)) {
            return Err(format!(
                "the {id} is made for a {mount}, which the {} hasn't",
                made.code
            ));
        }
        chosen.push(part);
    }
    let missing = |what: &str, id: &str| format!("there's no {what} {id} for the {}", family.id);
    let (parts, heads, manifolds) = (&made.parts, &family.heads, &family.manifolds);
    let head = (heads.iter().position(|head| head.id == parts.head))
        .ok_or_else(|| missing("head", &parts.head))?;
    let manifold = (manifolds.iter())
        .position(|manifold| manifold.id == parts.exhaust_manifold)
        .ok_or_else(|| missing("exhaust manifold", &parts.exhaust_manifold))?;
    if parts.turbo.is_some() && !manifolds[manifold].mounts {
        return Err(format!(
            "its {} has no mounts for turbos",
            parts.exhaust_manifold
        ));
    }
    let ecu = (contents.ecus.iter().position(|ecu| ecu.id == parts.ecu))
        .ok_or_else(|| format!("there's no ECU {}", parts.ecu))?;
    if contents.ecus[ecu].data.tuned_for.as_ref() != Some(&made.code) {
        return Err(format!(
            "its {} isn't tuned for the {}",
            parts.ecu, made.code
        ));
    }
    // What the block has itself, then the rest from its parts.
    let [pipe, catalyst, silencer] = made.exhaust.areas();
    let mut block = EngineHardware {
        name: String::new(),
        cylinders: family.layout.cylinders(),
        bore,
        exhaust: Exhaust {
            manifold: manifolds[manifold].manifold,
            pipe_area: pipe,
            cat_area: Some(catalyst),
            silencer_area: Some(silencer),
            leaves: [0.0; 3],
            open: 0.0,
        },
        cooling: Cooling {
            radiator_area: made.radiator.0,
            radiator_effectiveness: made.radiator.1,
            coolant_capacity: made.coolant_capacity,
            oil_capacity: made.oil_capacity,
            ..Cooling::default()
        },
        intake: Intake {
            filter_area: files::mm2(made.intake.filter),
            tract_volume: files::litres(made.intake.duct),
            ..EngineHardware::default().intake
        },
        injectors: None,
        map_sensor: None,
        ..EngineHardware::default()
    };
    heads[head].fit(&mut block);
    for (s, (slot, &part)) in slots.iter().zip(&chosen).enumerate() {
        if !NOT_IN_THE_BLOCK.contains(&s) {
            for effect in &slot.parts[part].effects {
                effect.apply(&mut block);
            }
        }
    }
    Ok(Version {
        code: made.code.clone(),
        name: product.name.clone(),
        block,
        preset: Preset {
            chosen,
            manifold,
            head,
            boost: made.boost,
            ecu,
        },
        octane: made.octane,
        charge: made.intake.charge.map(files::mm2),
    })
}

/// The mount each engine part (by its id) goes on, if it's made for something.
fn mounts(contents: &Contents) -> Vec<(&str, Option<String>)> {
    fn list<'a, K: EnginePart>(
        products: &'a [Product<K>],
        mounts: &mut Vec<(&'a str, Option<String>)>,
    ) {
        mounts.extend((products.iter()).map(|made| (made.id.as_str(), made.data.mount())));
    }
    let mut mounts = Vec::new();
    each_engine_part!(list(&contents, &mut mounts));
    mounts
}

/// The ECUs. A factory one is tuned for its engine as the factory builds it (with its turbo, its
/// intercooler and its boost): calibrated on that engine's maps, so `catalogue`'s families and
/// slots must be in place. A carburettor's tune is the injected engine's: it keeps only its idle
/// speed and rev limit, and it's what a programmable ECU fitted in its place starts from.
pub fn ecus(catalogue: &Catalogue, contents: &Contents) -> Result<Vec<EcuDef>, String> {
    let shared: Shared = std::sync::Arc::new(catalogue.clone());
    let made = |product: &Product<files::Ecu>| {
        let model = product.data.model();
        let tune = match &product.data.tuned_for {
            None => None,
            Some(code) => {
                let engine = Parts::factory_in(&shared, code)
                    .ok_or_else(|| format!("{}: there's no engine {code:?}", product.file))?;
                let hardware = engine.hardware();
                let maps = EngineMaps::for_hardware(&hardware);
                Some(Ecu::calibrated(&hardware, &maps, engine.octane(), model))
            }
        };
        Ok(EcuDef {
            id: product.id.clone(),
            name: product.name.clone(),
            model,
            factory: product.data.tuned_for.clone(),
            tune,
        })
    };
    contents.ecus.iter().map(made).collect()
}

#[cfg(test)]
mod tests {
    use crate::catalogue::{TURBO, builtin, with_every_variant};

    /// Every ECU's own tune is one a dyno would flash it with.
    #[test]
    fn every_factory_tune_goes_on_its_ecu() {
        for ecu in &with_every_variant().ecus {
            if let Some(tune) = &ecu.tune {
                assert_eq!(tune.fine(), Ok(()), "{}", ecu.id);
                assert_eq!(tune.model, ecu.model, "{}", ecu.id);
            }
        }
    }

    #[test]
    fn blocks_are_what_they_say() {
        let catalogue = builtin();
        assert_eq!(catalogue.families[0].versions[0].code, "B16");
        for family in &catalogue.families {
            for version in &family.versions {
                let hardware = &version.block;
                assert_eq!(
                    hardware.cylinders,
                    family.layout.cylinders(),
                    "{}",
                    version.code
                );
                // The code and the name give the displacement: "B16", "1.6 four".
                let litres = hardware.displacement() * 1e3;
                let digits: String = version.code.chars().filter(char::is_ascii_digit).collect();
                let coded = digits.parse::<f32>().unwrap() / 10.0;
                assert!(
                    (litres - coded).abs() < 0.06,
                    "{}: {litres} l",
                    version.code
                );
                assert!(
                    version.name.starts_with(&format!("{coded:.1} ")),
                    "{}",
                    version.name
                );
                let found = catalogue.find_engine(&version.code);
                assert_eq!(
                    found.map(|(f, _)| &catalogue.families[f].name),
                    Some(&family.name)
                );
            }
        }
    }

    /// Each version's block has its factory manifold, which has turbo mounts exactly when
    /// the factory fits a turbo (the D23T's).
    #[test]
    fn the_factory_manifolds_are_the_blocks_headers() {
        for family in &builtin().families {
            for version in &family.versions {
                let manifold = &family.manifolds[version.preset.manifold];
                let turbo = version.preset.chosen[TURBO] != 0;
                assert_eq!(manifold.mounts, turbo, "{}", version.code);
                assert_eq!(
                    manifold.manifold, version.block.exhaust.manifold,
                    "{}",
                    version.code
                );
            }
        }
    }

    /// The programmable ECUs switch cams and drive phasers, the 10 for up to ten
    /// cylinders (the V8s' phasers and any switching cams), the fuel injection conversion for
    /// eight; the stock ones (and the carburettors) only a dyno
    /// flashes.
    #[test]
    fn the_programmable_ecus_control_the_cams() {
        let catalogue = with_every_variant();
        let programmable = [
            ("ecu.programmable-4", 4),
            ("ecu.programmable-10", 10),
            ("ecu.efi-8", 8),
        ];
        for (id, cylinders) in programmable {
            let ecu = (catalogue.ecus.iter()).find(|e| e.id == id).unwrap();
            let model = ecu.model;
            assert!(model.switching && model.phasers && model.wideband, "{id}");
            assert!(!model.flashed && model.cylinders == cylinders, "{id}");
        }
        assert!((catalogue.ecus.iter()).all(|e| e.factory.is_none() || e.model.flashed));
    }

    #[test]
    fn springs_and_rods_are_made_for_the_redline() {
        for family in &builtin().families {
            for version in &family.versions {
                let hardware = &version.block;
                let redline = hardware.redline();
                assert!(
                    (5800.0..=9000.0).contains(&redline) && redline % 100.0 == 0.0,
                    "{}: {redline} rpm",
                    version.code
                );
                // The valves float before the rods are in danger, and a naturally
                // aspirated full load is far from buckling them.
                let load = hardware.rod_load(redline, 80e5);
                assert!(load < 0.7, "{}: rod load {load}", version.code);
            }
        }
    }
}
