//! Tests that hold the car tree's rework to what it promises: every stock car (and a few
//! changed ones) drives the same, and cars saved before still load as the same cars.
//!
//! - `testdata/fingerprint.txt`: what the simulation is given for each car (masses,
//!   axles, engine, drivetrain, brakes, aero), as text. A change to the tree's shape
//!   mustn't change it; a change meant to change physics re-blesses it
//!   (`CAR_SIM_BLESS=1`, then look at the diff).
//! - `testdata/saved/<name>.car`: the same cars as saved (`saved::write`) some time ago.
//!   They must load with today's catalogue, as the cars the fingerprint says.

use crate::car::CarSetup;
use crate::catalogue::{Shared, builtin};
use crate::physics::engine::EngineBuild;
use crate::spec::CarSpec;

const FINGERPRINT: &str = include_str!("testdata/fingerprint.txt");

/// The saved cars: (name, text).
const SAVED: [(&str, &str); 30] = [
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

/// Every stock car is its saved one: a trim saved before loads as the trim is now, part
/// for part.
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

/// The vented diverter valve vents, and the engine's maps are the stock ones (no bake).
#[test]
fn the_vented_diverter_valve_runs_on_the_stock_maps() {
    let catalogue = builtin();
    let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
    let mut parts = setup.engine.parts.clone();
    let stock = parts.hardware();
    assert!(!stock.turbo.unwrap().diverter.unwrap().vents);
    parts.chosen[super::parts::DIVERTER] = 1;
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
    let catalogue = builtin();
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
        heading: 0.0,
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
        keep: Vec::new(),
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
    // to a car workshop on its mounts and fitted with the plate.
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
    let workshop = shop(ShopKind::Car);
    let mut bench = Bench::new(catalogue, &workshop, &merrow, std::slice::from_ref(&mounts));
    let works = [
        Work::Fit {
            slots: vec![at(&merrow, Kind::EngineMounts)],
            supply: Supply::Held(0),
            keep: Vec::new(),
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
        ShopKind::Car,
        &turbo,
        vec![
            fit(manifold.clone(), "b.manifold.turbo"),
            fit(under(&manifold, 0), "turbocharger.45-mm"),
            fit(intercooler, "intercooler.medium"),
            fit(
                at(&turbo, Kind::EnginePart(crate::catalogue::DIVERTER)),
                "diverter-valve.recirculating",
            ),
        ],
    );
    turbo.cargo = vec![
        crate::items::Item::new(
            catalogue,
            by_id(catalogue, "turbocharger.38-mm").unwrap(),
            0,
        ),
        crate::items::Item::new(catalogue, by_id(catalogue, "vireo.mirror").unwrap(), 3),
    ];
    cars.push(("vireo.1-6r.turbo".into(), turbo));
    cars
}
