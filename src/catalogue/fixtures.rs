//! Tests that hold the car tree's rework to what it promises: every stock car (and a few
//! changed ones) drives the same, and cars saved in older formats still load.
//!
//! - `testdata/fingerprint.txt`: what the simulation is given for each car (masses,
//!   axles, engine, drivetrain, brakes, aero), as text. A change to the tree's shape
//!   mustn't change it; a change meant to change physics re-blesses it
//!   (`CAR_SIM_BLESS=1`, then look at the diff).
//! - `testdata/saved/<name>.car`: the same cars as saved in older formats (each file says
//!   its version). They must load, and drive as the fingerprint says.

use crate::car::CarSetup;
use crate::catalogue::{Shared, builtin};
use crate::physics::engine::EngineBuild;
use crate::spec::CarSpec;

const FINGERPRINT: &str = include_str!("testdata/fingerprint.txt");

/// The saved cars: (name, text).
const SAVED: [(&str, &str); 20] = [
    ("vireo.1-6", include_str!("testdata/saved/vireo.1-6.car")),
    ("vireo.2-0", include_str!("testdata/saved/vireo.2-0.car")),
    ("vireo.1-6r", include_str!("testdata/saved/vireo.1-6r.car")),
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
    // Saved in version 3 (the coupé came after it).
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
    // Saved in version 3 with their knuckles (the sixties pony car came after them).
    ("corwin.4-7", include_str!("testdata/saved/corwin.4-7.car")),
    (
        "corwin.4-7-auto",
        include_str!("testdata/saved/corwin.4-7-auto.car"),
    ),
    (
        "vireo.1-6.mid-engined",
        include_str!("testdata/saved/vireo.1-6.mid-engined.car"),
    ),
    (
        "tessel.2-0.awd",
        include_str!("testdata/saved/tessel.2-0.awd.car"),
    ),
    ("merrow.k20", include_str!("testdata/saved/merrow.k20.car")),
    (
        "vireo.1-6r.turbo",
        include_str!("testdata/saved/vireo.1-6r.turbo.car"),
    ),
];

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
    line("tank", format!("{:?} {:?}", setup.tank, setup.tank_at));
    line("axles", format!("{:?} {:?}", setup.front_z, setup.rear_z));
    line("front", format!("{:?}", setup.front));
    line("rear", format!("{:?}", setup.rear));
    line("steer", format!("{:?}", setup.max_steer));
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
            "chassis {} gearbox {} clutch {} final {:?} suspension {} bars {:?} wheels {:?} \
             camber {:?} pressure {:?} toe {:?} brakes {:?} {:?} ride {:?} wing {:?}",
            build.chassis,
            build.gearbox,
            build.clutch,
            build.final_drive,
            build.suspension,
            build.bars,
            build.wheels,
            build.camber,
            build.pressure,
            build.toe,
            build.brake_force,
            build.brake_balance,
            build.ride_height,
            build.wing
        ),
    );
    line(
        "parts",
        format!(
            "family {} version {} chosen {:?} manifold {} head {} bore {} timing {:?} {:?} \
             boost {:?} ecu {} header room {:?}",
            parts.family,
            parts.version,
            parts.chosen,
            parts.manifold,
            parts.head,
            parts.bore,
            parts.intake_timing,
            parts.exhaust_timing,
            parts.boost,
            parts.ecu,
            parts.header_room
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
    // An automatic's converter (a line only automatics have, so manuals read as before).
    if let Some(automatic) = engine.automatic {
        line("automatic", format!("{automatic:?}"));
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

/// Every saved car loads and drives as before.
#[test]
fn saved_cars_load_and_drive_as_before() {
    let catalogue = builtin();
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

/// Every stock car is its saved one: a trim saved in any older format loads as the trim
/// is now, part for part.
#[test]
fn saved_trims_load_as_the_trims() {
    let catalogue = builtin();
    for trim in &catalogue.trims {
        let (_, saved) = (SAVED.iter())
            .find(|(name, _)| *name == trim.id)
            .unwrap_or_else(|| panic!("no saved {}", trim.id));
        let (spec, _) = crate::saved::read(&catalogue, saved).expect("a car");
        assert_eq!(spec.car, trim.car, "{} isn't its trim", trim.id);
    }
}

/// Cars saved before the diverter valve had a slot get the stock recirculating one.
#[test]
fn old_turbo_cars_get_the_recirculating_valve() {
    use crate::items::Kind;
    let catalogue = builtin();
    for name in ["harlow.2-3t", "vireo.1-6r.turbo", "vireo.1-6"] {
        let (_, saved) = SAVED.iter().find(|(n, _)| *n == name).unwrap();
        let (spec, _) = crate::saved::read(&catalogue, saved).expect("a car");
        let kind = Kind::EnginePart(super::parts::DIVERTER);
        let valve = spec.car.find(&catalogue, kind).expect("a diverter valve");
        assert_eq!(valve.def(&catalogue).id, "diverter-valve.recirculating");
        let hardware = setup_of(&spec).engine.parts.hardware();
        if let Some(turbo) = hardware.turbo {
            assert!(!turbo.diverter.unwrap().vents, "{name}");
        }
    }
    // The vented valve vents, and the engine's maps are the stock ones (no bake).
    let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
    let mut parts = setup.engine.parts.clone();
    let stock = parts.hardware();
    parts.chosen[super::parts::DIVERTER] = 1;
    let vented = parts.hardware();
    assert!(vented.turbo.unwrap().diverter.unwrap().vents);
    use crate::physics::engine::maps::fingerprint;
    assert_eq!(fingerprint(&vented), fingerprint(&stock));
}

/// Cars saved before the steering knuckles had slots get the standard ones, and steer as
/// far as their chassis did.
#[test]
fn old_cars_get_standard_knuckles() {
    use crate::items::Kind;
    let catalogue = builtin();
    for (name, saved) in SAVED {
        // (The automatic trims and the sixties pony car came after the knuckles.)
        let after = name.ends_with("-auto") || name.starts_with("corwin");
        assert!(
            after || !saved.contains("knuckle"),
            "{name} was saved with knuckles"
        );
        let (spec, _) = crate::saved::read(&catalogue, saved).expect("a car");
        let knuckles: Vec<&str> = (spec.car.fitted(&catalogue, Kind::Knuckle))
            .map(|knuckle| knuckle.def(&catalogue).id.as_str())
            .collect();
        assert_eq!(knuckles, ["knuckle.standard"; 2], "{name}");
        let setup = setup_of(&spec);
        assert_eq!(setup.max_steer, setup.build.chassis().max_steer, "{name}");
    }
}

/// Writes the saved cars that have no file yet (a new trim's, a new changed car's) in
/// today's format (`saved::write`). The files there are kept: they're the older formats
/// the tests load, so one is only replaced by deleting it first. Each kept file must still
/// be the car the printer makes (its fingerprint), or the fixtures and the printer have
/// drifted apart.
#[test]
#[ignore]
fn write_saved_cars() {
    let catalogue = builtin();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/catalogue/testdata/saved");
    std::fs::create_dir_all(dir).unwrap();
    for (name, spec) in changed_cars(&catalogue) {
        let path = format!("{dir}/{name}.car");
        if let Ok(kept) = std::fs::read_to_string(&path) {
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
            crate::car::Car::new(0, setup, bevy::math::Vec3::ZERO, bevy::math::Quat::IDENTITY);
        car.fuel = crate::physics::fuel::Fuel::with(21.5, 95.0);
        let condition = crate::saved::Condition::of(&car);
        let text = crate::saved::write(&catalogue, &spec, &condition);
        std::fs::write(&path, text).unwrap();
    }
}

/// The trims, and the changed cars: the Vireo with its engine at the rear, the Tessel made
/// all-wheel drive with a floor tunnel, the Merrow with a K20 on its adapter plate, the
/// Vireo 1.6R with a turbo and intercooler and things in its trunk.
fn changed_cars(catalogue: &Shared) -> Vec<(String, CarSpec)> {
    use crate::fitting::{Bench, Supply, Work, mid_engined};
    use crate::items::{Kind, by_id};
    use crate::shops::{Shop, ShopKind};
    let shop = |kind| Shop {
        kind,
        name: "Shop".into(),
        at: Default::default(),
        sells: vec!["*".into()],
    };
    let new = |id: &str| Supply::Part {
        def: by_id(catalogue, id).unwrap_or_else(|| panic!("no {id}")) as u16,
        variant: 0,
        paint: 0,
    };
    // The path of the first slot of `kind` in the car's tree (the gearbox and the engine
    // hang on the engine mounts, on the front subframe).
    let at = |spec: &CarSpec, kind| {
        crate::fitting::path_of(catalogue, &spec.car, kind)
            .unwrap_or_else(|| panic!("no {kind:?} slot"))
    };
    let under = |path: &[u8], more: u8| [path, &[more]].concat();
    let run = |kind, spec: &CarSpec, works: Vec<Work>| {
        let shop = shop(kind);
        let mut bench = Bench::new(catalogue, &shop, spec, &[]);
        for work in &works {
            bench.work(work).unwrap();
        }
        bench.finish().unwrap().spec
    };
    let trim = |id: &str| CarSpec::of(&CarSetup::of_trim(catalogue, id).unwrap());
    let mut cars: Vec<(String, CarSpec)> = (catalogue.trims.iter())
        .map(|t| (t.id.clone(), trim(&t.id)))
        .collect();
    cars.push((
        "vireo.1-6.mid-engined".into(),
        mid_engined(catalogue, "vireo.1-6"),
    ));
    // The Tessel made all-wheel drive.
    let tessel = trim("tessel.2-0");
    let fit = |slot: Vec<u8>, id: &str| Work::Fit {
        slots: vec![slot],
        supply: new(id),
    };
    let gearbox = at(&tessel, Kind::Gearbox);
    let subframe = at(&tessel, Kind::RearSubframe);
    // The floor tunnel welded in at a chassis shop, then the rest at a car workshop.
    let welded = run(
        ShopKind::Chassis,
        &tessel,
        vec![fit(at(&tessel, Kind::Tunnel), "tessel.tunnel")],
    );
    let awd = run(
        ShopKind::Car,
        &welded,
        vec![
            fit(gearbox.clone(), "gearbox.k-5-speed-awd-transverse"),
            fit(under(&gearbox, 2), "centre.viscous"),
            fit(subframe.clone(), "tessel.rear-subframe.awd"),
            fit(under(&subframe, 0), "differential.limited-slip"),
            fit(under(&subframe, 1), "tessel.rear-drive-shafts.uprated"),
            fit(at(&tessel, Kind::PropShaft), "tessel.prop-shaft"),
        ],
    );
    cars.push(("tessel.2-0.awd".into(), awd));
    // The Merrow with a K20 (the Aldine's engine, without its transverse gearbox) on K
    // engine mounts, bolted to the roadster's gearbox by the K-to-R adapter plate: brought
    // to a tuning shop on its mounts and fitted with the plate.
    let merrow = trim("merrow.r80");
    let mut k20 = (catalogue.assemblies.iter())
        .find(|a| a.id == "engine.k20")
        .unwrap()
        .item
        .clone();
    let bellhousing = (k20.def(catalogue).slots.iter())
        .position(|slot| slot.kind == Kind::Gearbox)
        .unwrap();
    k20.slots[bellhousing] = None;
    let mut mounts = crate::items::Item::new(
        catalogue,
        by_id(catalogue, "merrow.engine-mounts.k-series").unwrap(),
        0,
    );
    mounts.slots[0] = Some(k20);
    let plate = crate::fitting::adapter_slot(catalogue, &merrow.car).unwrap();
    let tuning = shop(ShopKind::Tuning);
    let mut bench = Bench::new(catalogue, &tuning, &merrow, std::slice::from_ref(&mounts));
    let works = [
        Work::Fit {
            slots: vec![at(&merrow, Kind::EngineMounts)],
            supply: Supply::Held(0),
        },
        fit(plate, "adapter-plate.k-to-r"),
    ];
    for work in &works {
        bench.work(work).unwrap();
    }
    let mut k = bench.finish().unwrap().spec;
    k.cargo.clear();
    cars.push(("merrow.k20".into(), k));
    // The 1.6R with a turbo on a turbo manifold, an intercooler, and loose parts.
    let mut turbo = trim("vireo.1-6r");
    let manifold = at(&turbo, Kind::Manifold);
    let intercooler = at(&turbo, Kind::EnginePart(crate::catalogue::INTERCOOLER));
    turbo = run(
        ShopKind::Tuning,
        &turbo,
        vec![
            fit(manifold.clone(), "b.manifold.turbo"),
            fit(under(&manifold, 0), "turbocharger.medium"),
            fit(intercooler, "intercooler.large"),
        ],
    );
    turbo.cargo = vec![
        crate::items::Item::new(
            catalogue,
            by_id(catalogue, "turbocharger.small").unwrap(),
            0,
        ),
        crate::items::Item::new(catalogue, by_id(catalogue, "vireo.mirror").unwrap(), 3),
    ];
    cars.push(("vireo.1-6r.turbo".into(), turbo));
    cars
}
