//! Tests that hold the car tree's rework to what it promises: every stock car (and a few
//! changed ones) drives the same, and cars saved before still load as the same cars.
//!
//! - `testdata/fingerprint.txt`: what the simulation is given for each car (masses,
//!   axles, engine, drivetrain, brakes, aero), as text, its parts by id. A change to the tree's shape
//!   mustn't change it; a change meant to change physics re-blesses it
//!   (`CAR_SIM_BLESS=1`, then look at the diff).
//! - `testdata/saved/<name>.car`: the same cars as saved (`saved::write`) some time ago.
//!   They must load with today's catalogue, as the cars the fingerprint says.

use crate::car::CarSetup;
use crate::catalogue::{Shared, builtin};
use crate::items::Does;
use crate::physics::engine::EngineBuild;
use crate::spec::CarSpec;

const FINGERPRINT: &str = include_str!("testdata/fingerprint.txt");

/// The saved cars: (name, text).
const SAVED: [(&str, &str); 28] = [
    ("vireo.1-6", include_str!("testdata/saved/vireo.1-6.car")),
    ("vireo.2-0", include_str!("testdata/saved/vireo.2-0.car")),
    ("vireo.1-6r", include_str!("testdata/saved/vireo.1-6r.car")),
    (
        "vireo.1-6-tx",
        include_str!("testdata/saved/vireo.1-6-tx.car"),
    ),
    ("merrow.r80", include_str!("testdata/saved/merrow.r80.car")),
    ("tessel.2-0", include_str!("testdata/saved/tessel.2-0.car")),
    (
        "tessel.2-0r",
        include_str!("testdata/saved/tessel.2-0r.car"),
    ),
    ("aldine.2-0", include_str!("testdata/saved/aldine.2-0.car")),
    ("aldine.2-4", include_str!("testdata/saved/aldine.2-4.car")),
    ("bothy.2-4", include_str!("testdata/saved/bothy.2-4.car")),
    (
        "bothy.2-4-awd",
        include_str!("testdata/saved/bothy.2-4-awd.car"),
    ),
    (
        "harlow.2-3t",
        include_str!("testdata/saved/harlow.2-3t.car"),
    ),
    ("harlow.5-0", include_str!("testdata/saved/harlow.5-0.car")),
    (
        "harlow.2-3t-auto",
        include_str!("testdata/saved/harlow.2-3t-auto.car"),
    ),
    (
        "harlow.5-0-auto",
        include_str!("testdata/saved/harlow.5-0-auto.car"),
    ),
    (
        "harlow.5-0-drift",
        include_str!("testdata/saved/harlow.5-0-drift.car"),
    ),
    ("corwin.4-7", include_str!("testdata/saved/corwin.4-7.car")),
    (
        "corwin.4-7-auto",
        include_str!("testdata/saved/corwin.4-7-auto.car"),
    ),
    ("linnet.1-6", include_str!("testdata/saved/linnet.1-6.car")),
    ("skerry.2-0", include_str!("testdata/saved/skerry.2-0.car")),
    (
        "skerry.2-0s",
        include_str!("testdata/saved/skerry.2-0s.car"),
    ),
    ("pipit.1-5", include_str!("testdata/saved/pipit.1-5.car")),
    (
        "pipit.1-6-r4",
        include_str!("testdata/saved/pipit.1-6-r4.car"),
    ),
    ("shrike.3-6", include_str!("testdata/saved/shrike.3-6.car")),
    (
        "shrike.4-0-r",
        include_str!("testdata/saved/shrike.4-0-r.car"),
    ),
    (
        "shrike.3-7-tt",
        include_str!("testdata/saved/shrike.3-7-tt.car"),
    ),
    (
        "shrike.3-6-manual",
        include_str!("testdata/saved/shrike.3-6-manual.car"),
    ),
    (
        "vireo.1-6.k20",
        include_str!("testdata/saved/vireo.1-6.k20.car"),
    ),
];

/// The id of the part on the car doing `does`, if there's one: a place in one of the
/// catalogue's lists prints as what stands there, so a reorder of them changes nothing here.
fn fitted(setup: &CarSetup, does: Does) -> Option<&str> {
    let catalogue = &setup.build.catalogue;
    (setup.car.all().into_iter())
        .map(|item| item.def(catalogue))
        .find(|def| def.does == does)
        .map(|def| def.id.as_str())
}

/// `fitted`, of a part the car must have.
fn id(setup: &CarSetup, does: Does) -> &str {
    let what = format!("{does:?}");
    fitted(setup, does).unwrap_or_else(|| panic!("no part doing {what} on the car"))
}

/// The springs, dampers and top mounts fitted, by id and size.
fn springing(setup: &CarSetup) -> String {
    let catalogue = &setup.build.catalogue;
    let corners = crate::items::corner_parts(catalogue, &setup.car);
    let mounts = setup.car.fitted(catalogue, crate::items::Kind::TopMounts);
    let parts = ([0, 2].into_iter())
        .flat_map(|n| [corners[n].spring, corners[n].damper])
        .flatten()
        .chain(mounts);
    parts
        .map(|item| {
            let def = item.def(catalogue);
            match def.variants.get(item.variant) {
                Some(size) => format!("{} {}", def.id, size.name),
                None => def.id.clone(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The parts chosen of the catalogue's engine slots, by id, sorted; an empty mount and a
/// slot no part on the car has ("None" is chosen for both) aren't among them.
fn engine_parts(setup: &CarSetup) -> Vec<&str> {
    let slots = &setup.build.catalogue.slots;
    let chosen = &setup.engine.parts.chosen;
    let mut ids: Vec<&str> = (chosen.iter().enumerate())
        .filter_map(|(slot, &part)| {
            let name = &slots[slot].parts[part].name;
            let id = fitted(setup, Does::EnginePart { slot, part });
            assert!(id.is_some() || name == "None", "{name} isn't on the car");
            id
        })
        .collect();
    ids.sort_unstable();
    ids
}

/// What the simulation is given for a car, as text (floats exact).
pub fn fingerprint(setup: &CarSetup) -> String {
    let engine = &setup.engine;
    let parts = &engine.parts;
    let build = &setup.build;
    let mut text = String::new();
    let mut line = |name: &str, value: String| text += &format!("  {name}: {value}\n");
    line(
        "mass",
        format!("{:?} {:?}", setup.sprung_mass, setup.inertia),
    );
    line("driver", format!("{:?}", setup.driver_at));
    let tank = &setup.tank;
    line(
        "tank",
        format!(
            "Tank {{ litres: {:?}, at: {:?}, height: {:?} }} {:?}",
            tank.litres, tank.at, tank.height, setup.tank_at
        ),
    );
    line("axles", format!("{:?} {:?}", setup.front_z, setup.rear_z));
    // An axle as a whole car has it (every corner with its wheel and brake) reads
    // without `contact` and `braked`; each corner that differs from its axle is a line
    // of its own.
    let axle = |axle: &crate::physics::suspension::AxleSetup| {
        let text = format!("{axle:?}");
        text.replace(", contact: true, braked: true }", " }")
    };
    line("front", axle(&setup.front));
    line("rear", axle(&setup.rear));
    for (n, corner) in setup.corners.iter().enumerate() {
        if format!("{corner:?}") != format!("{:?}", setup.axle(n < 2)) {
            line(crate::items::CORNERS[n], format!("{corner:?}"));
        }
    }
    line(
        "steer",
        format!("{:?} {:?}", setup.max_steer, setup.ackermann),
    );
    line(
        "brakes",
        format!(
            "{:?} {:?} {:?} {:?}",
            setup.brake_torque, setup.brake_bias, setup.brakes, setup.handbrake_torque
        ),
    );
    line(
        "aero",
        format!(
            "{:?} {:?} {:?} {:?}",
            setup.drag_area, setup.downforce_area, setup.ground_area, setup.ground_effect
        ),
    );
    line(
        "body",
        format!("{:?} {:?} {:?}", setup.body_offset, setup.eye, setup.hull),
    );
    line(
        "build",
        format!(
            "chassis {} gearbox {} clutch {} final {:?} suspension {} bars {} wheels {} \
             camber {:?} pressure {:?} toe {:?} brakes {:?} perches {:?} wing {:?}",
            id(setup, Does::Chassis(build.chassis)),
            id(setup, Does::Gearbox(build.gearbox)),
            id(setup, Does::Clutch(build.clutch)),
            build.final_drive,
            springing(setup),
            [0, 1].map(|axle| build.bars[axle].label()).join(" "),
            (build.wheels)
                .map(|wheel| format!(
                    "{} {} {}",
                    wheel.rim.label(),
                    wheel.tire.label(),
                    id(setup, Does::Tire(wheel.compound))
                ))
                .join(", "),
            build.camber,
            build.pressure,
            build.toe,
            build.brake_balance,
            build.perches,
            build.wing
        ),
    );
    let family = parts.family;
    line(
        "parts",
        format!(
            "engine {} chosen {} manifold {} head {} bore {:?} timing {:?} {:?} \
             boost {:?} ecu {}",
            id(
                setup,
                Does::Block {
                    family,
                    version: parts.version
                }
            ),
            engine_parts(setup).join(" "),
            id(
                setup,
                Does::Manifold {
                    family,
                    manifold: parts.manifold
                }
            ),
            id(
                setup,
                Does::Head {
                    family,
                    head: parts.head
                }
            ),
            crate::items::OVERSIZES[parts.bore],
            parts.intake_timing,
            parts.exhaust_timing,
            parts.boost,
            id(setup, Does::Ecu(parts.ecu))
        ),
    );
    line("hardware", format!("{:?}", parts.hardware()));
    line(
        "drivetrain",
        format!(
            "clutch {:?} gearbox {:?} gears {:?} {:?} final {:?} shift {:?} {:?} drive {:?} \
             differentials {:?} centre {:?} shafts {:?}",
            engine.clutch_torque,
            engine.gearbox_torque,
            engine.gears,
            engine.reverse,
            engine.final_drive,
            engine.shift_time,
            engine.engage_time,
            engine.drive,
            engine.differentials,
            engine.centre,
            engine.shafts
        ),
    );
    // An automatic's converter (a line only automatics have, so manuals read as before),
    // a dog box's line likewise.
    if let Some(automatic) = engine.automatic {
        line("automatic", format!("{automatic:?}"));
    }
    if engine.dogs {
        line("dogs", "no synchros".into());
    }
    line(
        "cargo",
        format!(
            "{:?} {:?}",
            (setup.cargo.iter())
                .map(|item| item.def(&build.catalogue).id.clone())
                .collect::<Vec<_>>(),
            setup.cargo_load
        ),
    );
    text
}

/// The setup a car's spec makes.
fn setup_of(spec: &CarSpec) -> CarSetup {
    let (build, parts) = spec.car.resolve(&spec.build.catalogue).expect("a car");
    let engine = EngineBuild::of_parts(&parts);
    let mut setup = CarSetup::with_car(build, parts, engine, spec.car.clone());
    setup.set_cargo(spec.cargo.clone());
    setup
}

/// Each saved car read with today's catalogue, fingerprinted.
fn fingerprints(catalogue: &Shared) -> String {
    let mut text = String::new();
    for (name, saved) in SAVED {
        let (spec, _) = crate::saved::read(catalogue, saved)
            .unwrap_or_else(|why| panic!("{name} doesn't load: {why}"));
        text += &format!("{name}\n{}", fingerprint(&setup_of(&spec)));
    }
    text
}

/// Every saved car loads as the car it was: what it gives the simulation is what the
/// fingerprint says.
#[test]
fn saved_cars_load_as_their_fingerprints() {
    // (With the tests' own parts: the K20's mounts for the Vireo aren't the factory's.)
    let catalogue = crate::catalogue::with_every_variant();
    let now = fingerprints(&catalogue);
    if std::env::var_os("CAR_SIM_BLESS").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/catalogue/testdata/fingerprint.txt"
        );
        std::fs::write(path, &now).expect("the fingerprint written");
        return;
    }
    for (old, new) in FINGERPRINT.lines().zip(now.lines()) {
        assert_eq!(old, new, "a car drives otherwise than before");
    }
    assert_eq!(FINGERPRINT.lines().count(), now.lines().count());
}

/// Every stock car is its saved one: a trim saved before loads as the trim is now, part
/// for part, but for the instrument cluster: it keeps the design it was saved with (its
/// scales are the trim's).
#[test]
fn saved_trims_load_as_the_trims() {
    let catalogue = builtin();
    for trim in &catalogue.trims {
        let (_, saved) = (SAVED.iter())
            .find(|(name, _)| *name == trim.id)
            .unwrap_or_else(|| panic!("no saved {}", trim.id));
        let (mut spec, _) = crate::saved::read(&catalogue, saved).expect("a car");
        let cluster = |item: &crate::items::Item| match &catalogue.defs[item.def].does {
            Does::Cluster(cluster) => Some([cluster.speedo, cluster.revs, cluster.red]),
            _ => None,
        };
        let mut clusters = 0;
        for (saved, now) in spec.car.slots.iter_mut().zip(&trim.car.slots) {
            if let (Some(saved), Some(now)) = (saved, now)
                && let Some(scales) = cluster(now)
            {
                assert_eq!(cluster(saved), Some(scales), "{}'s cluster", trim.id);
                saved.def = now.def;
                clusters += 1;
            }
        }
        assert_eq!(clusters, 1);
        assert_eq!(spec.car, trim.car, "{} isn't its trim", trim.id);
    }
}

/// The vented diverter valve vents, and the engine's maps are the stock ones (no bake).
#[test]
fn the_vented_diverter_valve_runs_on_the_stock_maps() {
    let catalogue = crate::catalogue::with_every_variant();
    let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
    let mut parts = setup.engine.parts.clone();
    let stock = parts.hardware();
    assert!(!stock.turbo.unwrap().diverter.unwrap().vents);
    parts.fit("diverter-valve.vented-blow-off");
    let vented = parts.hardware();
    assert!(vented.turbo.unwrap().diverter.unwrap().vents);
    use crate::physics::engine::maps::fingerprint;
    assert_eq!(fingerprint(&vented), fingerprint(&stock));
}

/// Writes the saved cars that have no file yet, or an empty one (a new trim's, a new
/// changed car's)
/// (`saved::write`). The files there are kept (they're the cars saved before that must
/// keep loading), so one is only replaced by deleting it first. Each kept file must still
/// be the car the printer makes (its fingerprint), or the fixtures and the printer have
/// drifted apart.
#[test]
#[ignore]
fn write_saved_cars() {
    // (With the tests' own parts: the K20's mounts for the Vireo aren't the factory's.)
    let catalogue = crate::catalogue::with_every_variant();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/catalogue/testdata/saved");
    std::fs::create_dir_all(dir).unwrap();
    for (name, spec) in changed_cars(&catalogue) {
        let path = format!("{dir}/{name}.car");
        // (An empty file is none: `include_str!` needs a file for a new car.)
        if let Ok(kept) = std::fs::read_to_string(&path)
            && !kept.is_empty()
        {
            let (saved, _) = crate::saved::read(&catalogue, &kept).expect("a car");
            assert_eq!(
                fingerprint(&setup_of(&saved)),
                fingerprint(&setup_of(&spec)),
                "{name}: the saved car isn't the one the printer makes"
            );
            println!("kept {name}");
            continue;
        }
        println!("wrote {name}");
        let setup = setup_of(&spec);
        let mut car =
            crate::car::Car::new(setup, bevy::math::Vec3::ZERO, bevy::math::Quat::IDENTITY);
        car.fuel = crate::physics::fuel::Fuel::with(21.5, crate::physics::fuel::Grade::PUMP);
        let condition = crate::saved::Condition::of(&car);
        let text = crate::saved::write(&catalogue, &spec, &condition);
        std::fs::write(&path, text).unwrap();
    }
}

/// The trims, and a changed car: the Vireo with a K20 (the Aldine's engine, with its
/// gearbox) on K engine mounts and the K20's ECU, things in its trunk.
fn changed_cars(catalogue: &Shared) -> Vec<(String, CarSpec)> {
    use crate::fitting::{Bench, Supply, Work};
    use crate::items::{Item, Kind, by_id};
    use crate::shops::{Shop, ShopKind};
    let new = |id: &str| Supply::Part {
        def: by_id(catalogue, id).unwrap_or_else(|| panic!("no {id}")) as u16,
        variant: 0,
        paint: 0,
    };
    // The path of the first slot of `kind` in the car's tree (the engine hangs on the
    // engine mounts, on the front subframe).
    let at = |spec: &CarSpec, kind| {
        crate::fitting::path_of(catalogue, &spec.car, kind)
            .unwrap_or_else(|| panic!("no {kind:?} slot"))
    };
    let trim = |id: &str| CarSpec::of(&CarSetup::of_trim(catalogue, id).unwrap());
    let mut cars: Vec<(String, CarSpec)> = (catalogue.trims.iter())
        .map(|t| (t.id.clone(), trim(&t.id)))
        .collect();
    // Brought to a car workshop on its mounts, fitted with its ECU.
    let vireo = trim("vireo.1-6");
    let k20 = (catalogue.assemblies.iter())
        .find(|a| a.id == "engine.k20")
        .unwrap()
        .item
        .clone();
    let mut mounts = Item::new(
        catalogue,
        by_id(catalogue, "vireo.engine-mounts.k-series").unwrap(),
        0,
    );
    mounts.slots[0] = Some(k20);
    let workshop = Shop {
        kind: ShopKind::named("car"),
        name: "Shop".into(),
        at: Default::default(),
        heading: 0.0,
        sells: vec!["*".into()],
    };
    let mut bench = Bench::new(catalogue, &workshop, &vireo, std::slice::from_ref(&mounts));
    let works = [
        Work::Fit {
            slots: vec![at(&vireo, Kind::EngineMounts)],
            supply: Supply::Held(0),
            keep: Vec::new(),
        },
        Work::Fit {
            slots: vec![at(&vireo, Kind::Ecu)],
            supply: new("ecu.k20"),
            keep: Vec::new(),
        },
    ];
    for work in &works {
        bench.work(work).unwrap();
    }
    // (With shafts from the K's gearbox to the hatch's hubs, the tests' too.)
    for work in crate::fitting::drive_set(catalogue, &workshop, &bench.car).0 {
        bench.work(&work).unwrap();
    }
    let mut k = bench.finish().unwrap().spec;
    k.cargo = vec![
        Item::new(
            catalogue,
            by_id(catalogue, "lambda-sensor.wideband").unwrap(),
            0,
        ),
        Item::new(catalogue, by_id(catalogue, "vireo.mirror").unwrap(), 3),
    ];
    cars.push(("vireo.1-6.k20".into(), k));
    cars
}
