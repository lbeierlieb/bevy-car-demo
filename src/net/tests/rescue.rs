//! While the server carries a player's car, their gauges show the server's car.

use super::*;
use crate::car::{Button, Presses, ServerDriven, Spectating};
use crate::input::WheelInput;

/// Anna's car on the server and hers, once her game drives it.
fn started(listener: &LoopbackListener) -> (App, App) {
    let mut server = server(listener);
    let mut anna = driver(listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    (server, anna)
}

/// `button` pressed, and a frame run.
fn press(server: &mut App, anna: &mut App, button: Button) {
    (anna.world_mut().resource_mut::<Presses>())
        .counters
        .press(button);
    run(&mut [server, anna], 1);
}

fn carried(anna: &App) -> bool {
    anna.world().resource::<Spectating>().notice().is_some()
}

/// Calls the rescue and runs until Anna's game knows the server has her car.
fn call(server: &mut App, anna: &mut App) {
    press(server, anna, Button::Reset);
    for _ in 0..30 {
        if carried(anna) {
            return;
        }
        run(&mut [server, anna], 1);
    }
    panic!("no rescue came");
}

/// Runs until the car is hers again and stands still.
fn set_down(server: &mut App, anna: &mut App) {
    let mut frames = 0;
    while carried(anna) {
        run(&mut [server, anna], 1);
        frames += 1;
        assert!(frames < 60 * 60, "never set down");
    }
    run(&mut [server, anna], 120);
}

/// The server's copy of Anna's car.
fn theirs(server: &mut App) -> Car {
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peer = peers.single(server.world()).unwrap();
    peer.shadow.latest().expect("the server's car").clone()
}

/// How many of the server's states corrected hers.
fn corrected(anna: &App) -> usize {
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    prediction.corrections().0
}

/// Called with the engine revving (the throttle held down all along), the car's revs fall
/// to idle on Anna's own car as on the server's, a little every frame, while it stays where
/// the server has it; out of gear, the parking brake on.
#[test]
fn a_car_called_for_rescue_at_high_revs_shows_them_fall_to_idle() {
    let listener = LoopbackListener::default();
    let (mut server, mut anna) = started(&listener);
    teleport(&mut anna, |car| car.drivetrain.neutral());
    anna.world_mut().resource_mut::<WheelInput>().throttle = Some(1.0);
    run(&mut [&mut server, &mut anna], 120);
    let revving = car(&mut anna).drivetrain.rpm;
    let idle = car(&mut anna).setup.engine.idle_rpm();
    assert!(revving > 3.0 * idle, "{revving} rpm");
    let at = car(&mut anna).body.position;
    call(&mut server, &mut anna);
    let mut revs = vec![car(&mut anna).drivetrain.rpm];
    for _ in 0..180 {
        run(&mut [&mut server, &mut anna], 1);
        let car = car(&mut anna);
        assert!(car.body.position.distance(at) < 0.2, "moved");
        revs.push(car.drivetrain.rpm);
    }
    // Falling, it's another number every frame: not the ten states a second.
    let falling: Vec<f32> = (revs.windows(2))
        .filter(|w| (1.5 * idle..0.8 * revving).contains(&w[0]))
        .map(|w| w[1] - w[0])
        .collect();
    assert!(falling.len() > 5, "{revs:?}");
    let most = falling.iter().fold(0.0f32, |most, by| most.max(-by));
    println!(
        "falls {} frames, {most:.0} rpm in one at most",
        falling.len()
    );
    assert!(falling.iter().all(|by| *by < 0.0), "{falling:?}");
    let even = 0.7 * revving / falling.len() as f32;
    assert!(most < 4.0 * even, "{most} rpm in a frame: {falling:?}");
    let ours = car(&mut anna).clone();
    let there = theirs(&mut server);
    let rpm = ours.drivetrain.rpm;
    assert!((rpm - idle).abs() < 200.0, "{rpm} rpm, idle {idle}");
    assert!((rpm - there.drivetrain.rpm).abs() < 100.0);
    assert!(ours.drivetrain.running && ours.parking_brake);
    assert_eq!(ours.drivetrain.selected_gear(), 0);
    assert!(ours.shaft_speed().abs() < 0.1);
    assert!((ours.fuel.litres() - there.fuel.litres()).abs() < 0.001);
}

/// Called with the engine off, or on the move, her gauges show it; set down, it's off as on
/// the server, and her game drives it on as the server does.
#[test]
fn a_car_carried_with_its_engine_off_shows_it_and_is_set_down_so() {
    let listener = LoopbackListener::default();
    let (mut server, mut anna) = started(&listener);
    teleport(&mut anna, |car| {
        car.drivetrain.neutral();
        car.rolling(15.0);
    });
    run(&mut [&mut server, &mut anna], 10);
    // Switched off as the rescue has it already: her game only hears so from the server.
    call(&mut server, &mut anna);
    let speed = car(&mut anna).shaft_speed();
    assert!(speed > 5.0, "{speed} m/s");
    let change = |car: &mut Car| car.drivetrain.switch_off();
    let mut peers = (server.world_mut()).query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    change(peer.shadow.car_mut().unwrap());
    run(&mut [&mut server, &mut anna], 240);
    let ours = car(&mut anna).clone();
    assert!(!ours.drivetrain.running && ours.drivetrain.switched_off());
    assert!(ours.drivetrain.rpm < 5.0, "{} rpm", ours.drivetrain.rpm);
    assert!(ours.shaft_speed().abs() < 0.1, "{}", ours.shaft_speed());
    set_down(&mut server, &mut anna);
    let driven = anna
        .world_mut()
        .query_filtered::<(), (With<Car>, With<ServerDriven>)>()
        .iter(anna.world())
        .count();
    assert_eq!(driven, 0);
    let there = theirs(&mut server);
    let ours = car(&mut anna).clone();
    assert!(!there.drivetrain.running && there.drivetrain.switched_off());
    assert!(!ours.drivetrain.running && ours.drivetrain.switched_off());
    assert!(ours.body.position.distance(there.body.position) < 0.01);
    let before = corrected(&anna);
    run(&mut [&mut server, &mut anna], 120);
    assert_eq!(corrected(&anna), before, "her car isn't the server's");
}

/// A state of another car's (a lent one that isn't here yet) changes nothing.
#[test]
fn a_state_of_another_car_changes_nothing() {
    use crate::car::CarSetup;
    use crate::snapshot;
    let terrain = Terrain::flat();
    let mut car = Car::standing(CarSetup::named("vireo.1-6"), &terrain);
    let mut automatic = Car::standing(CarSetup::named("harlow.5-0-auto"), &terrain);
    automatic.drivetrain.shift_to(&automatic.setup.engine, 1);
    let before = snapshot::save(&car);
    car.load_inside(&snapshot::save(&automatic));
    assert_eq!(snapshot::save(&car), before);
    // One of its own: all but where it is.
    let mut elsewhere = car.clone();
    elsewhere.body.position.x += 50.0;
    elsewhere.drivetrain.switch_off();
    elsewhere.refuel(0.3);
    car.load_inside(&snapshot::save(&elsewhere));
    assert_eq!(car.body.position.x, -480.0);
    assert!(car.drivetrain.switched_off());
    assert_eq!(car.fuel.litres(), elsewhere.fuel.litres());
}
