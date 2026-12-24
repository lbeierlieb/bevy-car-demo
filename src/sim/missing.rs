//! Cars lacking parts they need (every slot is optional): without an engine it rolls and
//! never starts; an engine lacking a part is dead weight that never fires and needs no
//! maps; without a gearbox, or with one that doesn't bolt on, the engine revs freely and
//! nothing's driven; a prop shaft with nothing to turn it leaves the rear undriven. A bare
//! shell lies still on its body, three wheels and a body corner stand still, bare rims
//! grip little, no springs sit on the bump stops, no dampers bounce on, no brakes roll on.
//! Each goes over the wire and is saved as it is, and its state loads to the bit.

use super::{STEP, step_car};
use crate::car::tests_with_parts::fit;
use crate::car::{Car, CarSetup};
use crate::catalogue::builtin;
use crate::items::Kind;
use crate::maths;
use crate::net::wire::{decode_with, encode};
use crate::physics::drivetrain::Drive;
use crate::physics::engine::parts::Fitted;
use crate::spec::CarSpec;
use crate::terrain::Terrain;
use bevy::math::{Quat, Vec3, Vec3Swizzles};
use std::f32::consts::FRAC_PI_2;

/// Trim `trim` with `change` made to its tree, as a game sends it and as it's saved: both
/// read back as they are (no slot left empty is filled as one new since it was saved).
fn changed(
    trim: &str,
    change: impl FnOnce(&crate::catalogue::Catalogue, &mut crate::items::Item),
) -> CarSpec {
    let catalogue = builtin();
    let mut spec = CarSpec::of(&CarSetup::of_trim(&catalogue, trim).unwrap());
    change(&catalogue, &mut spec.car);
    let read: CarSpec = decode_with(&encode(&spec), Some(&catalogue)).expect("a car all the same");
    let condition = crate::saved::Condition::of_parts(
        &catalogue,
        &read.car,
        30.0,
        crate::physics::fuel::Grade::PUMP,
    );
    let text = crate::saved::write(&catalogue, &read, &condition);
    let (saved, _) = crate::saved::read(&catalogue, &text).expect("saved as it is");
    assert_eq!(saved, read);
    read
}

/// Trim `trim` with the slots called `slots` emptied wherever they are (see `changed`).
fn without(trim: &str, slots: &[&str]) -> CarSpec {
    changed(trim, |catalogue, car| fit(catalogue, car, slots, None))
}

/// Trim `trim` as it comes.
fn stock(trim: &str) -> CarSpec {
    CarSpec::of(&CarSetup::of_trim(&builtin(), trim).unwrap())
}

/// `spec`'s car standing on flat ground, parking brake off, rolling at `speed` (m/s), with
/// the starter held if `crank` and the gas at `throttle` in first gear (an automatic in D),
/// after `seconds`; whether its engine ran at any time. Its state loads to the bit then.
fn run(spec: &CarSpec, speed: f32, crank: bool, throttle: f32, seconds: f32) -> (Car, bool) {
    let terrain = Terrain::flat();
    let setup = spec.setup_with(spec.stock_maps().expect("maps at hand"));
    let mut car = Car::standing(setup, &terrain);
    car.rolling(speed);
    car.drivetrain.automatic = true;
    car.drivetrain.shift_to(&car.setup.engine, 1);
    car.controls.throttle = throttle;
    let mut ran = false;
    for _ in 0..(seconds / STEP) as usize {
        car.drivetrain.starter = crank;
        step_car(&mut car, &terrain, STEP);
        ran |= car.drivetrain.running;
        assert!(car.drivetrain.rpm.is_finite() && car.body.position.is_finite());
    }
    assert!(crate::snapshot::sound(&mut car, &mut Vec::new()));
    crate::snapshot::assert_drives_on(&car, &terrain);
    (car, ran)
}

#[test]
fn a_car_without_an_engine_rolls_and_never_starts() {
    let stock = CarSetup::of_trim(&builtin(), "vireo.1-6").unwrap();
    let spec = without("vireo.1-6", &["Engine"]);
    assert_eq!(spec.parts.fitted, Fitted::Absent);
    assert!(
        spec.car
            .find(&spec.build.catalogue, Kind::LongBlock)
            .is_none()
    );
    let line = crate::items::driveline(&spec.build.catalogue, &spec.car);
    assert!(!line.driven);
    // The engine and its transverse gearbox, with its differential, weigh nothing now.
    let catalogue = builtin();
    let differential = stock.car.find(&catalogue, Kind::Differential).unwrap();
    let setup = spec.setup();
    let gone = stock
        .engine
        .parts
        .family()
        .built_mass(&stock.engine.build.hardware)
        + stock.build.gearbox().mass
        + differential.def(&catalogue).mass;
    let lighter = stock.sprung_mass - setup.sprung_mass;
    assert!((lighter - gone).abs() < 0.01, "{lighter} {gone}");
    // Pushed, it rolls on; the starter turns nothing, and nothing's heard of an engine.
    let (car, ran) = run(&spec, 5.0, true, 1.0, 2.0);
    assert!(!ran && car.drivetrain.rpm == 0.0);
    assert!(!car.drivetrain.cranking());
    assert!(!crate::audio::EngineRun::of(&car.drivetrain).running);
    assert!(car.forward_speed().abs() > 4.0, "{}", car.forward_speed());
    assert!(car.stranded());
}

/// An engine without its cylinder head never fires on the starter and is built on blank
/// maps however its parts are set (no maps are baked or asked for: the game's thread
/// would count a bake); it weighs its parts.
#[test]
fn an_engine_without_its_head_is_dead_weight() {
    use crate::physics::engine::maps::{EngineMaps, game_side_here, stray_bakes};
    let spec = changed("vireo.1-6", |catalogue, car| {
        fit(catalogue, car, &["Cylinder head"], None);
        // Cam timing whose maps aren't shipped.
        let block = crate::items::find_mut(catalogue, car, Kind::LongBlock).unwrap();
        block.knobs[0] = 6.0;
    });
    let catalogue = spec.build.catalogue.clone();
    assert_eq!(spec.parts.fitted, Fitted::Lacking);
    let why = crate::items::engine_lacks(&catalogue, &spec.car).unwrap();
    assert!(why.contains("cylinder head"), "{why}");
    assert!(EngineMaps::stock(&spec.parts.hardware()).is_none());
    game_side_here();
    assert!(crate::workshop::maps_for(&spec.parts).is_some());
    let setup = spec.setup_with(spec.stock_maps().unwrap());
    assert_eq!(stray_bakes(), 0);
    let built = spec.parts.family().built_mass(&spec.parts.hardware());
    let stock = CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
    let lighter = stock.sprung_mass - setup.sprung_mass;
    assert!(lighter > 0.0 && lighter < built, "{lighter} of {built}");
    // Cranked it turns over, never firing; the gearbox is still there.
    assert!(setup.engine.connected);
    let (car, ran) = run(&spec, 0.0, true, 0.3, 3.0);
    assert!(!ran);
    assert!(car.stranded());
    // Heard: the starter and the compressions it turns over (as cranking any engine).
    assert!(car.drivetrain.cranking() && car.drivetrain.rpm > 0.0);
    assert!(crate::audio::EngineRun::of(&car.drivetrain).running);
}

/// An engine without its exhaust manifold runs, its exhaust blowing out of the ports into the bay: on
/// maps of its own, past any turbo and sensor, unmuffled, lighter by the manifold, and on the hot air
/// it blows there until the car drives on.
#[test]
fn without_a_manifold_the_exhaust_blows_out_of_the_ports() {
    use crate::audio::EngineCharacter;
    use crate::physics::engine::maps::EngineMaps;
    let catalogue = builtin();
    for (trim, turbo) in [("vireo.1-6", false), ("pipit.1-6-r4", true)] {
        let stock = CarSetup::of_trim(&catalogue, trim).unwrap();
        // (The turbo off, its diverter valve has nothing to do: saved, it's gone.)
        let spec = changed(trim, |catalogue, car| {
            fit(catalogue, car, &["Exhaust manifold"], None);
            if turbo {
                let valves = &catalogue.slots[crate::catalogue::DIVERTER];
                let none = &valves.parts[valves.none.unwrap()].id;
                fit(catalogue, car, &[&valves.name], Some(none));
            }
        });
        assert_eq!(spec.parts.fitted, Fitted::Whole, "{trim}");
        let hardware = spec.parts.hardware();
        assert!(EngineMaps::stock(&hardware).is_none());
        assert!(stock.engine.build.hardware.turbo.is_some() == turbo && hardware.turbo.is_none());
        assert!(hardware.intercooler.is_none() && !hardware.wideband && !hardware.egt_probe);
        let line = spec.parts.exhaust.as_ref().unwrap();
        assert_eq!(line.open, 1.0);
        assert_eq!((line.catalyst, line.silencer), (None, None));
        let setup = spec.setup();
        let manifold = stock.car.find(&catalogue, Kind::Manifold).unwrap();
        let mass = manifold.def(&catalogue).mass;
        let lighter = stock.sprung_mass - setup.sprung_mass;
        assert!(lighter > mass - 0.01, "{lighter} {mass}");
        assert!(turbo || lighter < mass + 0.01, "{lighter} {mass}");
        let loud = |setup: &CarSetup| EngineCharacter::of(&setup.engine).exhaust.muffle;
        assert!(loud(&setup) == 0.0 && loud(&stock) > 0.2);
        // Held against the brakes it warms its bay, driven on the air clears it.
        let build = &setup.engine.build;
        let mut engine = crate::physics::engine::Engine::default();
        let mut runs = |airspeed: f32, seconds: f32| {
            engine.airspeed = airspeed;
            for _ in 0..(seconds / STEP) as usize {
                engine.step(build, 1.0, 4000.0, true, STEP);
            }
            assert_eq!(engine.actuators.trim, 0.0);
            assert!(engine.torque(build, 4000.0) > 70.0);
            engine.bay
        };
        let (standing, driving) = (runs(0.0, 120.0), runs(30.0, 120.0));
        println!("{trim}: the bay {standing:.0} K warmer standing, {driving:.0} K at 30 m/s");
        assert!((15.0..100.0).contains(&standing), "{standing}");
        assert!(driving < 0.3 * standing, "{driving}");
        assert!(engine.intake_air() > crate::physics::engine::AMBIENT_TEMPERATURE);
        // And the car pulls away.
        let terrain = Terrain::flat();
        let mut car = Car::standing(setup, &terrain);
        car.drivetrain.automatic = true;
        car.drivetrain.shift_to(&car.setup.engine, 1);
        car.controls.throttle = 1.0;
        for _ in 0..(4.0 / STEP) as usize {
            step_car(&mut car, &terrain, STEP);
        }
        assert!(
            car.forward_speed() > 10.0,
            "{trim}: {}",
            car.forward_speed()
        );
        crate::snapshot::assert_drives_on(&car, &terrain);
    }
}

/// Without its gearbox the roadster's engine runs and revs freely in "first", the car
/// standing; it's lighter by the gearbox.
#[test]
fn without_a_gearbox_the_engine_revs_freely() {
    let catalogue = builtin();
    let merrow = "merrow.r80";
    let stock = CarSetup::of_trim(&catalogue, merrow).unwrap();
    let spec = without(merrow, &["Gearbox"]);
    assert!(spec.parts.runs());
    let setup = spec.setup();
    assert!(!setup.engine.connected);
    let lighter = stock.sprung_mass - setup.sprung_mass;
    assert!(
        (lighter - stock.build.gearbox().mass).abs() < 0.01,
        "{lighter}"
    );
    let (car, ran) = run(&spec, 0.0, false, 1.0, 1.5);
    assert!(ran && car.drivetrain.running);
    assert!(car.drivetrain.rpm > 4000.0, "{}", car.drivetrain.rpm);
    assert!(car.forward_speed().abs() < 0.1, "{}", car.forward_speed());
}

/// An F-pattern gearbox (the Corwin's) in the roadster doesn't bolt to its V10: nothing's
/// driven, the engine runs.
#[test]
fn a_gearbox_that_doesnt_bolt_drives_nothing() {
    let spec = changed("merrow.r80", |catalogue, car| {
        let corwin = (catalogue.trims.iter())
            .find(|trim| trim.id == "corwin.4-7")
            .expect("the Corwin");
        let gearbox = corwin
            .car
            .find(catalogue, crate::items::Kind::Gearbox)
            .unwrap();
        assert_eq!(
            gearbox.def(catalogue).id,
            "gearbox.4-speed-inline-f-pattern"
        );
        *crate::items::find_mut(catalogue, car, crate::items::Kind::Gearbox).unwrap() =
            gearbox.clone();
    });
    let line = crate::items::driveline(&spec.build.catalogue, &spec.car);
    assert!(!line.driven);
    assert!(line.problem.unwrap().contains("doesn't bolt"));
    let (car, ran) = run(&spec, 0.0, false, 1.0, 1.5);
    assert!(ran && car.drivetrain.rpm > 4000.0, "{}", car.drivetrain.rpm);
    assert!(car.forward_speed().abs() < 0.1, "{}", car.forward_speed());
    assert!(car.stranded());
}

/// A prop shaft (the all-wheel-drive trim's, in the floor's tunnel) behind the front-drive
/// gearbox turns nothing: the fronts drive the car, the rears roll.
#[test]
fn a_prop_shaft_without_a_transfer_leaves_the_rear_undriven() {
    let spec = changed("bothy.2-4", |catalogue, car| {
        fit(catalogue, car, &["Prop shaft"], Some("bothy.prop-shaft"));
    });
    let line = crate::items::driveline(&spec.build.catalogue, &spec.car);
    assert!(line.driven && line.drive == Drive::Front);
    assert!(line.problem.unwrap().contains("nothing to turn it"));
    let (car, _) = run(&spec, 0.0, false, 0.5, 2.0);
    assert!(car.forward_speed().abs() > 3.0, "{}", car.forward_speed());
}

/// Taken off at a shop, a part the engine needs in the car (the radiator) stays off when
/// the car is saved and read again: not filled as a slot new since.
#[test]
fn a_part_the_engine_needs_stays_off_when_saved() {
    let spec = without("vireo.1-6", &["Radiator"]);
    assert_eq!(spec.parts.fitted, Fitted::Lacking);
    let why = crate::items::engine_lacks(&spec.build.catalogue, &spec.car).unwrap();
    assert!(why.contains("radiator"), "{why}");
}

/// Without its fuel tank, or without the pump in it, a car runs on nothing: the starter turns the
/// engine, and the shop says why it doesn't start. Lighter by the tank; a new tank isn't empty.
#[test]
fn without_a_fuel_tank_or_its_pump_it_doesnt_run() {
    let catalogue = builtin();
    for (slot, why) in [
        ("Fuel tank", "The car has no fuel tank"),
        ("Fuel pump", "The fuel tank has no pump"),
    ] {
        let spec = without("harlow.2-3t", &[slot]);
        assert_eq!(spec.parts.fitted, Fitted::Lacking);
        let lacks = crate::items::engine_lacks(&spec.build.catalogue, &spec.car);
        assert_eq!(lacks.as_deref(), Some(why));
        let (_, ran) = run(&spec, 0.0, true, 0.3, 3.0);
        assert!(!ran, "{slot}");
    }
    let stock = CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
    let whole = Car::new(stock.clone(), Vec3::Y, Quat::IDENTITY);
    let bare = without("harlow.2-3t", &["Fuel tank"]).setup_with(stock.engine.build.maps.clone());
    let lighter = stock.sprung_mass - bare.sprung_mass;
    assert!((9.0..15.0).contains(&lighter), "{lighter}");
    let empty = whole.rebuilt(bare);
    assert_eq!(empty.fuel.litres(), 0.0);
    let back = empty.rebuilt(stock);
    assert!((1.0..10.0).contains(&back.fuel.litres()));
}

/// Trim `trim` with the parts in the slots `slots` of the shell taken off (wherever they
/// are), and the tires off the wheels in `bare` (their slots' names), as a game sends it and
/// as it's saved (see `changed`).
fn stripped(trim: &str, slots: &[&str], bare: &[&str]) -> CarSpec {
    changed(trim, |catalogue, car| {
        if !slots.is_empty() {
            fit(catalogue, car, slots, None);
        }
        for wheel in bare {
            let tire = wheel.replace("Wheel", "Tire");
            fit(catalogue, car, &[&tire], None);
        }
    })
}

/// Every slot of the trim's shell emptied: a bare shell.
fn bare_shell(trim: &str) -> CarSpec {
    changed(trim, |catalogue, car| {
        car.slots.iter_mut().for_each(|place| *place = None);
        let _ = catalogue;
    })
}

/// How a car came to rest: the most its body moved (m/s, rad/s) and how far it went and its
/// height changed (m) over the last 10 s of `seconds`, its speeds at the end, and the most
/// its energy (kinetic and potential, J) grew over that of 10 s in.
#[derive(Debug)]
struct Rest {
    speed: f32,
    turning: f32,
    crept: f32,
    height: f32,
    end_speed: f32,
    end_turning: f32,
    gained: f32,
}

/// `spec`'s car put down on `terrain` at the origin facing `yaw` (the parking brake on,
/// in neutral), left alone for `seconds`: how it came to rest (see `Rest`).
fn rest(spec: &CarSpec, terrain: &Terrain, yaw: f32, seconds: f32) -> (Car, Rest) {
    let setup = spec.setup_with(spec.stock_maps().expect("maps at hand"));
    let mut car = Car::spawn_at(setup, terrain, 0.0, 0.0, yaw);
    // Parked: the parking brake on (as `Car::drive` pulls it for a car spawned).
    car.controls.handbrake = 1.0;
    let energy = |car: &Car| {
        let body = &car.body;
        let v = body.velocity_at(body.center_of_mass());
        let spin = body.rotation.inverse() * body.angular_velocity;
        0.5 * body.mass * v.length_squared()
            + 0.5 * (body.inertia * spin * spin).element_sum()
            + body.mass * 9.81 * body.center_of_mass().y
    };
    let steps = (seconds / STEP) as usize;
    let watch = steps - (10.0 / STEP) as usize;
    let (mut start, mut least, mut most, mut from) = (0.0, f32::MAX, f32::MIN, Vec3::ZERO);
    let mut stats = Rest {
        speed: 0.0,
        turning: 0.0,
        crept: 0.0,
        height: 0.0,
        end_speed: 0.0,
        end_turning: 0.0,
        gained: f32::MIN,
    };
    for step in 0..steps {
        step_car(&mut car, terrain, STEP);
        assert!(car.body.position.is_finite() && car.body.velocity.is_finite());
        if step == (10.0 / STEP) as usize {
            start = energy(&car);
        }
        if step > (10.0 / STEP) as usize {
            stats.gained = stats.gained.max(energy(&car) - start);
        }
        if step == watch {
            from = car.body.position;
        }
        if step >= watch {
            stats.speed = stats.speed.max(car.body.velocity.length());
            stats.turning = stats.turning.max(car.body.angular_velocity.length());
            stats.crept = stats.crept.max(car.body.position.distance(from));
            least = least.min(car.body.position.y);
            most = most.max(car.body.position.y);
        }
    }
    stats.height = most - least;
    stats.end_speed = car.body.velocity.length();
    stats.end_turning = car.body.angular_velocity.length();
    assert!(crate::snapshot::sound(&mut car, &mut Vec::new()));
    crate::snapshot::assert_drives_on(&car, terrain);
    (car, stats)
}

/// Came to rest and stays there: no jitter, creep or energy coming from nowhere.
fn assert_rests(what: &str, rest: &Rest) {
    println!("{what}: {rest:?}");
    assert!(rest.speed < 0.01 && rest.turning < 0.01, "{what}: {rest:?}");
    assert!(
        rest.crept < 0.005 && rest.height < 0.002,
        "{what}: {rest:?}"
    );
    assert!(
        rest.end_speed < 0.005 && rest.end_turning < 0.005,
        "{what}: {rest:?}"
    );
    assert!(rest.gained < 1.0, "{what}: {rest:?}");
}

/// A bare shell (no subframes, wheels or anything else) lies on its body, on flat ground
/// and across and along a slope, and stays put; it's put down just clear of the ground.
/// Its corners weigh only their hubs and touch nothing.
#[test]
fn a_bare_shell_rests_on_its_body() {
    let spec = bare_shell("vireo.1-6");
    let setup = spec.setup();
    for corner in &setup.corners {
        assert!(!corner.contact && !corner.braked);
        assert!(corner.unsprung_mass > 0.0 && corner.wheel_inertia > 0.0);
        assert_eq!((corner.spring_rate, corner.damping), (0.0, 0.0));
    }
    assert_eq!((setup.front.roll_bar, setup.rear.roll_bar), (0.0, 0.0));
    let flat = Terrain::flat();
    let car = Car::spawn_at(setup.clone(), &flat, 0.0, 0.0, 0.0);
    let bottom = car.setup.hull.placed(car.body.position, car.body.rotation);
    let clear = bottom.center.y - bottom.half.y;
    assert!(clear > 0.0 && clear < 0.02, "{clear}");
    let (_, flat_rest) = rest(&spec, &flat, 0.0, 30.0);
    assert_rests("flat", &flat_rest);
    let slope = Terrain::tilted(0.2);
    for (what, yaw) in [("across the slope", 0.0), ("along the slope", FRAC_PI_2)] {
        let (car, stats) = rest(&spec, &slope, yaw, 30.0);
        assert_rests(what, &stats);
        assert!(
            car.body.position.xz().length() < 0.3,
            "{}",
            car.body.position
        );
    }
    // The formula car's box reaches out to its wheels and sits lowest.
    let (_, skerry) = rest(&bare_shell("skerry.2-0"), &flat, 0.0, 30.0);
    assert_rests("the formula car's shell, flat", &skerry);
}

/// The hatch with its rear right wheel off rests on three wheels and that corner of its
/// body, on flat ground and on a slope; it's stranded.
#[test]
fn three_wheels_rest() {
    let spec = without("vireo.1-6", &["Wheel, rear right"]);
    let setup = spec.setup();
    let contact = setup.corners.map(|corner| corner.contact);
    assert_eq!(contact, [true, true, true, false]);
    let stock = CarSetup::of_trim(&builtin(), "vireo.1-6").unwrap();
    let gone = stock.corners[3].unsprung_mass - setup.corners[3].unsprung_mass;
    let wheel = (stock.build.catalogue).wheel_mass(&stock.build.wheels[1]);
    assert!((gone - wheel).abs() < 1e-3, "{gone} {wheel}");
    let (car, flat) = rest(&spec, &Terrain::flat(), 0.0, 30.0);
    assert_rests("three wheels, flat", &flat);
    assert!(car.stranded());
    let (_, sloped) = rest(&spec, &Terrain::tilted(0.2), FRAC_PI_2, 30.0);
    assert_rests("three wheels, slope", &sloped);
    // Without its knuckle a front wheel hangs on nothing.
    let spec = without("vireo.1-6", &["Steering knuckle, front left"]);
    assert!(!spec.setup().corners[0].contact);
}

/// The hatch on bare front rims: they roll on their flanges, slip and grip a fraction of a
/// tire, so it pulls away far slower than on its tires.
#[test]
fn bare_rims_grip_little() {
    let stock = changed("vireo.1-6", |_, _| {});
    let spec = stripped(
        "vireo.1-6",
        &[],
        &["Wheel, front left", "Wheel, front right"],
    );
    let setup = spec.setup();
    let rim = setup.build.wheels[0].rim;
    assert!((setup.corners[0].tire.radius - rim.radius()).abs() < 0.02);
    assert!(setup.corners[0].tire.radius < setup.front.tire.radius - 0.05);
    assert!(setup.corners[0].unsprung_mass < setup.front.unsprung_mass);
    let launch = |spec: &CarSpec| {
        let terrain = Terrain::flat();
        let mut car = Car::standing(spec.setup_with(spec.stock_maps().unwrap()), &terrain);
        car.drivetrain.automatic = true;
        car.drivetrain.shift_to(&car.setup.engine, 1);
        car.controls.throttle = 1.0;
        let mut grip: f32 = 0.0;
        for _ in 0..(3.0 / STEP) as usize {
            step_car(&mut car, &terrain, STEP);
            if let Some(c) = car.corners[0].contact {
                grip = grip.max(maths::hypot(c.tire.fx, c.tire.fy) / c.load);
            }
        }
        (car.forward_speed(), grip)
    };
    let (fast, tire) = launch(&stock);
    let (slow, rims) = launch(&spec);
    println!("3 s: {fast:.1} m/s on tires (grip {tire:.2}), {slow:.1} on rims ({rims:.2})");
    assert!(slow < 0.5 * fast, "{slow} {fast}");
    assert!(rims < 0.4 && tire > 0.8, "{rims} {tire}");
}

/// Without springs the hatch sits down on its bump rubbers (or its body); without dampers it
/// bounces on longer than with them; without brakes it rolls on with the pedal floored.
#[test]
fn without_springs_dampers_or_brakes() {
    let flat = Terrain::flat();
    let stock = changed("vireo.1-6", |_, _| {});
    let springs = [
        "Spring, front left",
        "Spring, front right",
        "Spring, rear left",
        "Spring, rear right",
    ];
    let (low, stats) = rest(&without("vireo.1-6", &springs), &flat, 0.0, 15.0);
    assert_rests("no springs", &stats);
    let (high, _) = rest(&stock, &flat, 0.0, 15.0);
    let dropped = high.body.position.y - low.body.position.y;
    let hull = low.setup.hull.placed(low.body.position, low.body.rotation);
    let clear = hull
        .corners()
        .map(|p| p.y)
        .into_iter()
        .fold(f32::MAX, f32::min);
    let travel = low.corners.each_ref().map(|c| c.travel);
    println!("no springs: {dropped:.3} m lower, floor {clear:.3} m up, travel {travel:?}");
    assert!(dropped > 0.03, "{dropped}");
    // On its bump rubbers (the stock kit's touch 60 mm up and squash to the hard stop at
    // 120 mm: it sits some 85 mm up on them, from past 120 on the hard stops before the
    // rubbers) or its body.
    assert!(
        clear < 0.01 || travel.iter().all(|&t| t > 0.07),
        "{clear} {travel:?}"
    );
    // Dropped from a hand's breadth up: how long until the body stays still.
    let dampers = springs.map(|slot| slot.replace("Spring", "Damper"));
    let undamped = without("vireo.1-6", &dampers.each_ref().map(String::as_str));
    let settles = |spec: &CarSpec| {
        let mut car = Car::spawn_at(spec.setup(), &flat, 0.0, 0.0, 0.0);
        let mut last = 0.0;
        for step in 0..(10.0 / STEP) as usize {
            step_car(&mut car, &flat, STEP);
            if car.body.velocity.y.abs() > 0.02 {
                last = step as f32 * STEP;
            }
        }
        last
    };
    let (damped, bouncing) = (settles(&stock), settles(&undamped));
    println!("still after {damped:.2} s with dampers, {bouncing:.2} s without");
    assert!(bouncing > 2.0 * damped, "{bouncing} {damped}");
    // No brakes: floored, it rolls on.
    let brakes = |part: &str| {
        let slots = springs.map(|slot| slot.replace("Spring", part));
        without("vireo.1-6", &slots.each_ref().map(String::as_str))
    };
    let spec = brakes("Brake caliper");
    assert!(spec.setup().corners.iter().all(|corner| !corner.braked));
    let braking = |spec: &CarSpec| {
        let mut car = Car::standing(spec.setup(), &flat);
        car.rolling(10.0);
        car.controls.brake = 1.0;
        for _ in 0..(1.0 / STEP) as usize {
            step_car(&mut car, &flat, STEP);
        }
        car.forward_speed()
    };
    let (stops, rolls) = (braking(&stock), braking(&spec));
    println!("braking 1 s from 10 m/s: {stops:.1} m/s with brakes, {rolls:.1} without");
    assert!(stops < 5.0 && rolls > 8.0, "{stops} {rolls}");
    // Any part of it missing, it does nothing; without a master cylinder no pedal does, though the
    // handbrake still holds the rears. Without the booster the foot presses alone.
    for spec in [
        brakes("Brake disc"),
        brakes("Brake pads"),
        without("vireo.1-6", &["Brake master cylinder"]),
    ] {
        let rolls = braking(&spec);
        assert!(rolls > 8.0, "{rolls}");
    }
    let dry = without("vireo.1-6", &["Brake master cylinder"]).setup();
    assert!(dry.brake_torque == 0.0 && dry.corners.iter().all(|corner| corner.braked));
    assert!(dry.handbrake_torque > 0.0);
    let hard = without("vireo.1-6", &["Brake booster"]).setup();
    let share = hard.brake_torque / stock.setup().brake_torque;
    assert!((share - 1.0 / 2.2).abs() < 0.01, "{share}");
    // What's missing weighs nothing.
    let (whole, bare) = (stock.setup(), brakes("Brake disc").setup());
    let lighter = whole.corners[0].unsprung_mass - bare.corners[0].unsprung_mass;
    assert!((lighter - 3.9).abs() < 1e-3, "{lighter}");
}

/// The limited slip between a bare hub and a wheel on the ground doesn't shake the light hub to and
/// fro: standing at idle in neutral with a front wheel off, nothing turns, and nothing's pulled.
#[test]
fn a_limited_slip_leaves_a_bare_hub_at_rest() {
    for trim in ["vireo.2-0", "pipit.1-6-r4"] {
        let spec = without(trim, &["Wheel, front left"]);
        assert_ne!(
            spec.setup().engine.differentials[0],
            crate::physics::drivetrain::Differential::OPEN
        );
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(spec.setup(), &terrain, 0.0, 300.0, 0.0);
        car.start_engine();
        car.corners[0].omega = 0.5;
        let mut most = [0.0f32; 4];
        for step in 0..600 {
            step_car(&mut car, &terrain, STEP);
            if step >= 300 {
                for (most, corner) in most.iter_mut().zip(&car.corners) {
                    *most = most.max(corner.omega.abs());
                }
            }
        }
        assert!(car.drivetrain.running);
        println!("{trim}: {most:?}");
        assert!(most.iter().all(|omega| *omega < 0.2), "{trim}: {most:?}");
    }
}

/// Without any one piece of the drive, from the clutch to the shafts, a car runs its engine and goes
/// nowhere (or on its other axle, with all four driven), says why, and pushed it rolls.
#[test]
fn without_a_piece_of_the_drive_the_engine_runs_alone() {
    for (trim, slot) in [
        ("vireo.1-6", "Clutch"),
        ("vireo.1-6", "Differential"),
        ("vireo.1-6", "Front drive shafts"),
        ("harlow.5-0", "Rear axle drive"),
        ("harlow.5-0", "Differential"),
        ("harlow.5-0", "Rear drive shafts"),
        ("harlow.5-0", "Prop shaft"),
        ("harlow.5-0-auto", "Clutch"),
        ("shrike.3-6", "Clutch"),
        ("shrike.3-6", "Rear drive shafts"),
    ] {
        let spec = without(trim, &[slot]);
        let line = crate::items::driveline(&spec.build.catalogue, &spec.car);
        assert!(
            !line.driven && line.problem.is_some(),
            "{trim} without its {slot}"
        );
        let (car, ran) = run(&spec, 0.0, true, 0.5, 2.0);
        assert!(ran, "{trim} without its {slot}");
        assert!(car.forward_speed().abs() < 0.1, "{trim} without its {slot}");
        let (car, _) = run(&spec, 5.0, false, 0.0, 1.0);
        assert!(car.forward_speed() > 3.0, "{trim} without its {slot}");
    }
    let spec = without("shrike.3-7-tt", &["Front axle drive"]);
    let line = crate::items::driveline(&spec.build.catalogue, &spec.car);
    assert!(line.driven && line.drive == Drive::Rear);
    assert!(line.problem.unwrap().contains("front axle drive"));
}

/// `trim`'s engine on `spec`'s hardware, held flat out at `rpm` for `seconds` from light load.
fn flat_out(spec: &CarSpec, rpm: f32, seconds: f32) -> (crate::physics::engine::Engine, f32) {
    let setup = spec.setup();
    let build = &setup.engine.build;
    let mut engine = crate::physics::engine::Engine::default();
    engine.airspeed = 20.0;
    for _ in 0..(3.0 / STEP) as usize {
        engine.step(build, 0.12, rpm, true, STEP);
    }
    for _ in 0..(seconds / STEP) as usize {
        engine.step(build, 1.0, rpm, true, STEP);
    }
    let torque = engine.torque(build, rpm);
    (engine, torque)
}

/// Without its filter an engine breathes a little more freely, unfiltered; without the inlet pipe too it
/// draws the bay's warm air.
#[test]
fn without_an_air_filter_or_an_inlet_pipe_it_breathes_the_bays_air() {
    let catalogue = builtin();
    for (trim, rpm) in [("vireo.1-6", 5500.0), ("pipit.1-6-r4", 5500.0)] {
        let stock = stock(trim);
        let bare = without(trim, &["Air filter"]);
        let none = without(trim, &["Air filter", "Inlet pipe"]);
        let breath = |spec: &CarSpec| spec.parts.intake.clone().unwrap();
        assert_eq!((breath(&stock).bay, breath(&stock).unfiltered), (0.0, 0.0));
        assert!(breath(&bare).area > breath(&stock).area && breath(&bare).unfiltered == 1.0);
        assert_eq!(breath(&none).bay, 1.0);
        let [(cold, all), (_, freer), (warm, less)] =
            [&stock, &bare, &none].map(|spec| flat_out(spec, rpm, 30.0));
        println!(
            "{trim}: {all:.0} N·m, without a filter {freer:.0}, without an inlet pipe {less:.0}"
        );
        assert!(
            (0.93..1.06).contains(&(freer / all)),
            "{trim}: {freer} {all}"
        );
        assert!(less < all && less > 0.8 * all, "{trim}: {less} {all}");
        assert!(warm.intake_air() > cold.intake_air() + 2.0);
        let open = crate::geometry::open_places(&catalogue, &none.car, &none.parts);
        assert!(
            open.iter().any(|(_, why)| why.contains("No inlet pipe")),
            "{open:?}"
        );
        let open = crate::geometry::open_places(&catalogue, &bare.car, &bare.parts);
        assert!(
            open.iter().any(|(_, why)| why.contains("No air filter")),
            "{open:?}"
        );
    }
}

/// Without a charge pipe, or with one come off, no boost gets to the engine: it runs on air at ambient
/// pressure and gets the car home, while the turbo blows into the open with nothing to hold it.
#[test]
fn without_a_charge_pipe_theres_no_boost() {
    use crate::physics::engine::AMBIENT_PRESSURE;
    let catalogue = builtin();
    for trim in [
        "harlow.2-3t",
        "pipit.1-6-r4",
        "shrike.3-7-tt",
        "skerry.2-0s",
    ] {
        let (whole, all) = flat_out(&stock(trim), 4500.0, 6.0);
        assert!(whole.damage.popped == [0.0; 2] && whole.boost_pressure > AMBIENT_PRESSURE + 2e4);
        for slots in [
            &["Hot charge pipe"][..],
            &["Cold charge pipe"],
            &["Hot charge pipe", "Cold charge pipe"],
        ] {
            let spec = without(trim, slots);
            let (engine, torque) = flat_out(&spec, 4500.0, 6.0);
            let max = spec
                .parts
                .hardware()
                .turbo
                .map_or(f32::INFINITY, |turbo| turbo.max_speed());
            println!(
                "{trim} without {slots:?}: {torque:.0} of {all:.0} N·m, boost {:.0} Pa, turbo at {:.2}, wear {:.3}",
                engine.boost_pressure - AMBIENT_PRESSURE,
                engine.turbo_speed / max,
                engine.damage.turbo,
            );
            assert!(engine.boost_pressure <= AMBIENT_PRESSURE + 1.0);
            assert!((0.25..0.95).contains(&(torque / all)));
            let open = crate::geometry::open_places(&catalogue, &spec.car, &spec.parts);
            assert!(
                open.iter()
                    .any(|(_, why)| why.contains("no boost gets to the engine")),
                "{open:?}"
            );
        }
    }
    // And the car gets home.
    let (car, ran) = run(
        &without("harlow.2-3t", &["Cold charge pipe"]),
        0.0,
        true,
        1.0,
        8.0,
    );
    assert!(ran && car.forward_speed() > 12.0, "{}", car.forward_speed());
}

/// A charge pipe comes off its joints at more boost than they hold, and stays off, saved and in the
/// snapshot, until it's put back at a shop. The factory's hold twice what their cars make at the most.
#[test]
fn a_charge_pipe_comes_off_at_too_much_boost() {
    use crate::physics::engine::AMBIENT_PRESSURE;
    let catalogue = builtin();
    for trim in &catalogue.trims {
        let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
        let hardware = &setup.engine.build.hardware;
        if !hardware.has_charge_pipes() {
            continue;
        }
        let mut engine = crate::physics::engine::Engine::default();
        let mut most = 0.0_f32;
        let redline = hardware.redline();
        // (On and off the gas at every speed, for what it overshoots.)
        for step in 0..(60.0 / STEP) as usize {
            let t = step as f32 * STEP;
            let rpm = redline * (0.4 + 0.6 * (t % 12.0) / 12.0);
            engine.step(
                &setup.engine.build,
                if t % 3.0 < 2.4 { 1.0 } else { 0.0 },
                rpm,
                true,
                STEP,
            );
            most = most.max(engine.boost_pressure - AMBIENT_PRESSURE);
        }
        let holds = hardware.intake.holds;
        println!(
            "{}: most {:.2} bar, held to {:.2} and {:.2}",
            trim.id,
            most / 1e5,
            holds[0] / 1e5,
            holds[1] / 1e5
        );
        assert!(
            holds.iter().all(|holds| *holds > 1.8 * most),
            "{}: {most}",
            trim.id
        );
        assert_eq!(engine.damage.popped, [0.0; 2]);
    }
    let mut setup = CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
    setup.engine.build.hardware.intake.holds[1] = 0.6e5;
    let terrain = Terrain::flat();
    let mut car = Car::standing(setup, &terrain);
    car.drivetrain.automatic = true;
    car.drivetrain.shift_to(&car.setup.engine, 1);
    car.controls.throttle = 1.0;
    for _ in 0..(10.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    let engine = &car.drivetrain.engine;
    assert_eq!(engine.damage.popped, [0.0, 1.0]);
    let says = engine.damage.failures(4);
    assert!(
        says.iter()
            .any(|why| why.contains("cold charge pipe has come off")),
        "{says:?}"
    );
    assert!(engine.boost_pressure <= AMBIENT_PRESSURE + 1.0 && car.forward_speed() > 12.0);
    crate::snapshot::assert_drives_on(&car, &terrain);
    // On the part, and off it again at a shop.
    let mut tree = car.setup.car.clone();
    crate::saved::Condition::of(&car).put_on(&catalogue, &mut tree);
    let kind = Kind::Piping(crate::physics::exhaust::Stage::Cold);
    let pipe = tree.find(&catalogue, kind).unwrap();
    assert!(crate::fitting::came_off(&catalogue, pipe));
}

/// Without a throttle body or an intake manifold an engine can't run, and the shop says why.
#[test]
fn without_a_throttle_body_or_an_intake_manifold_it_cant_run() {
    let catalogue = builtin();
    for trim in ["vireo.1-6", "pipit.1-6-r4"] {
        for slot in ["Throttle body", "Intake manifold"] {
            let spec = without(trim, &[slot]);
            assert!(!spec.parts.runs(), "{trim} without its {slot}");
            let why = crate::items::engine_lacks(&catalogue, &spec.car).unwrap();
            assert!(why.to_lowercase().contains(&slot.to_lowercase()), "{why}");
        }
    }
}
