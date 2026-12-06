//! Cars lacking parts they need (every slot is optional): without an engine it rolls and
//! never starts; an engine lacking a part is dead weight that never fires and needs no
//! maps; without a gearbox, or with one that doesn't bolt on, the engine revs freely and
//! nothing's driven; a prop shaft with nothing to turn it leaves the rear undriven. Each
//! goes over the wire and is saved as it is, and its state loads to the bit.

use super::{STEP, step_car};
use crate::car::tests_with_parts::fit;
use crate::car::{Car, CarSetup};
use crate::catalogue::builtin;
use crate::items::Kind;
use crate::net::wire::{decode_with, encode};
use crate::physics::drivetrain::Drive;
use crate::physics::engine::parts::Fitted;
use crate::spec::CarSpec;
use crate::terrain::Terrain;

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
    let condition = crate::saved::Condition::of_parts(&catalogue, &read.car, 30.0, 95.0);
    let text = crate::saved::write(&catalogue, &read, &condition);
    let (saved, _) = crate::saved::read(&catalogue, &text).expect("saved as it is");
    assert_eq!(saved, read);
    read
}

/// Trim `trim` with the slots called `slots` emptied wherever they are (see `changed`).
fn without(trim: &str, slots: &[&str]) -> CarSpec {
    changed(trim, |catalogue, car| fit(catalogue, car, slots, None))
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
    // The engine and its transverse gearbox weigh nothing now.
    let setup = spec.setup();
    let gone = stock
        .engine
        .parts
        .family()
        .built_mass(&stock.engine.build.hardware)
        + stock.build.gearbox().mass;
    let lighter = stock.sprung_mass - setup.sprung_mass;
    assert!((lighter - gone).abs() < 0.01, "{lighter} {gone}");
    // Pushed, it rolls on; the starter turns nothing.
    let (car, ran) = run(&spec, 5.0, true, 1.0, 2.0);
    assert!(!ran && car.drivetrain.rpm == 0.0);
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

/// The roadster's gearbox with the K-to-R adapter plate on it doesn't bolt to its own V10
/// (they bolt straight together): nothing's driven, the engine runs.
#[test]
fn a_gearbox_that_doesnt_bolt_drives_nothing() {
    let spec = changed("merrow.r80", |catalogue, car| {
        fit(
            catalogue,
            car,
            &["Adapter plate"],
            Some("adapter-plate.k-to-r"),
        );
    });
    let line = crate::items::driveline(&spec.build.catalogue, &spec.car);
    assert!(!line.driven);
    assert!(line.problem.unwrap().contains("bolts straight"));
    let (car, ran) = run(&spec, 0.0, false, 1.0, 1.5);
    assert!(ran && car.drivetrain.rpm > 4000.0, "{}", car.drivetrain.rpm);
    assert!(car.forward_speed().abs() < 0.1, "{}", car.forward_speed());
    assert!(car.stranded());
}

/// A prop shaft (in its welded tunnel) behind the front-drive gearbox turns nothing: the
/// fronts drive the car, the rears roll.
#[test]
fn a_prop_shaft_without_a_transfer_leaves_the_rear_undriven() {
    let spec = changed("tessel.2-0", |catalogue, car| {
        fit(catalogue, car, &["Floor tunnel"], Some("tessel.tunnel"));
        fit(catalogue, car, &["Prop shaft"], Some("tessel.prop-shaft"));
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
