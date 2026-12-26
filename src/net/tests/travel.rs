//! Quick travel: the server flies a player's car to a travel point, or says why not.

use super::*;
use crate::car::Spectating;
use crate::travel::TravelPoint;
use crate::travel::flight::{ARCING, CAUGHT, TRIP};

/// The one travel point of the tests' server: 4 km east of the start (far beyond `NEAR`
/// of either end at the trip's middle), facing east.
const FAR: Vec2 = Vec2::new(4000.0, 0.0);

/// A server whose one travel point is `FAR`.
fn travel_server(listener: &LoopbackListener) -> App {
    let mut app = server(listener);
    let server = app.world_mut().remove_resource::<Server>().unwrap();
    app.insert_resource(server.with_travel(vec![TravelPoint {
        name: "Faraway".into(),
        at: FAR,
        heading: 90.0,
    }]));
    app
}

/// What the server said about the trip asked last, if it refused it.
fn refused(app: &App) -> Option<String> {
    let now = app.world().resource::<Time<Real>>().elapsed_secs_f64();
    connection(app).refusal(now).map(str::to_string)
}

fn notice(app: &App) -> Option<String> {
    let spectating = app.world().resource::<Spectating>();
    spectating.notice().map(str::to_string)
}

/// Anna, stopped, asks to go to the travel point: a rocket flies her car there in
/// `flight::TRIP` (Ben sees it scripted, with the rocket's clock, up over the clouds, its
/// nose along the way it's drawn going between the states), and
/// sets it down on the point facing its way, in neutral with the parking brake on, the
/// engine as it was. Asked again while it flies, she's told it has her car already.
#[test]
fn quick_travel_flies_the_car_to_the_point_for_everyone_to_see() {
    let listener = LoopbackListener::default();
    let mut server = travel_server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 30.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    assert_eq!(connection(&anna).travel.len(), 1, "told where travel goes");
    assert_ne!(connection(&anna).rocket, 0, "told the rocket's model");
    let running = car(&mut anna).drivetrain.running;
    anna.world_mut().resource_mut::<Connection>().travel_to(0);
    let mut frames = 0;
    while notice(&anna).is_none() {
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        frames += 1;
        assert!(frames < 30, "not taken up");
    }
    assert_eq!(refused(&anna), None);
    let told = notice(&anna).unwrap();
    assert!(told.starts_with("Flying to Faraway\nLanding in "), "{told}");
    // Ben sees her car flown by the rocket, high up.
    let (mut seen, mut highest, mut own_middle) = (false, f32::MIN, false);
    // Where Ben drew her rocket last frame, and how often its nose was checked.
    let (mut drawn_before, mut pointed): (Option<Vec3>, usize) = (None, 0);
    let flown = |app: &mut App, highest: &mut f32| {
        (app.world_mut().query::<&RemoteCar>())
            .iter(app.world())
            .filter_map(RemoteCar::latest)
            .filter(|state| state.scripted && state.rocket.is_some())
            .inspect(|state| *highest = highest.max(state.position.y))
            .count()
            > 0
    };
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    // Asked again: it has her car already.
    anna.world_mut().resource_mut::<Connection>().travel_to(0);
    run(&mut [&mut server, &mut anna, &mut ben], 5);
    let why = refused(&anna).expect("not refused");
    assert!(why.contains("already"), "{why}");
    frames += 125;
    while notice(&anna).is_some() {
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        seen |= flown(&mut ben, &mut highest);
        // Ben draws her rocket pointing the way it goes, as it climbs away.
        let drawn = (ben.world_mut().query::<(&RemoteCar, &Transform)>())
            .iter(ben.world())
            .find_map(|(car, at)| Some((car.rocket_at(car.shown_at())?, *at)));
        if let Some((rocket, at)) = drawn {
            let arcing = (ARCING + 0.1..CAUGHT - 0.1).contains(&rocket.clock);
            if let Some(before) = drawn_before.filter(|_| arcing) {
                let way = at.translation - before;
                if way.length() / FRAME as f32 > 30.0 {
                    let along = (at.rotation * Vec3::NEG_Z).dot(way.normalize());
                    assert!(along > 0.97, "{along} at {:.2} s", rocket.clock);
                    pointed += 1;
                }
            }
            drawn_before = Some(at.translation);
        } else {
            drawn_before = None;
        }
        // She sees her own car all the way too (the server sends it wherever it is).
        let ours = connection(&anna).car;
        own_middle |= (anna.world_mut().query::<&RemoteCar>())
            .iter(anna.world())
            .filter(|car| Some(car.id) == ours)
            .filter_map(RemoteCar::latest)
            .any(|state| state.rocket.is_some() && (1500.0..2500.0).contains(&state.position.x));
        frames += 1;
        assert!(frames < 60 * 30, "never set down");
    }
    assert!(seen, "Ben doesn't see her flown");
    assert!(highest > 400.0, "flown only {highest} m up");
    assert!(
        pointed > 10,
        "her rocket's nose checked only {pointed} times"
    );
    assert!(
        own_middle,
        "Anna doesn't see her car in the middle of its way"
    );
    // (The notice goes a round trip after the server sets the car down.)
    let took = frames as f32 * FRAME as f32;
    println!("{took:.2} s with the notice");
    assert!((took - TRIP).abs() < 0.3, "{took} s, {TRIP} s wanted");
    // Set down: on the point facing east, in neutral with the parking brake on, the
    // engine as it was, here as on the server.
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let ours = car(&mut anna);
    assert!(
        ours.body.position.xz().distance(FAR) < 0.2,
        "{}",
        ours.body.position
    );
    let heading = (-crate::car::heading(ours.body.rotation).to_degrees()).rem_euclid(360.0);
    assert!((heading - 90.0).abs() < 1.0, "facing {heading}°");
    assert!(ours.parking_brake && ours.drivetrain.gear == 0);
    assert_eq!(ours.drivetrain.running, running);
    let there = on_server(&mut server, "Anna").unwrap();
    assert!(car(&mut anna).body.position.distance(there) < 0.2);
}

/// Refused, with the reason, while the car moves, in an event (its lobby too), and for a
/// point that isn't there; the car stays where it is, the player's.
#[test]
fn quick_travel_is_refused_while_moving_and_in_an_event() {
    use crate::events::round::Action;
    let listener = LoopbackListener::default();
    let mut server = travel_server(&listener);
    let events = crate::events::parse("hunt 0 0 0 Hunt").unwrap();
    (server.world_mut().resource_mut::<Server>()).set_events(events);
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 60);
    let ask = |anna: &mut App, server: &mut App, to: u16| {
        anna.world_mut().resource_mut::<Connection>().travel_to(to);
        run(&mut [server, anna], 5);
        refused(anna)
    };
    // Moving.
    for _ in 0..10 {
        teleport(&mut anna, |car| {
            car.body.velocity = Vec3::new(5.0, 0.0, 0.0)
        });
        run(&mut [&mut server, &mut anna], 1);
    }
    teleport(&mut anna, |car| {
        car.body.velocity = Vec3::new(5.0, 0.0, 0.0)
    });
    run(&mut [&mut server, &mut anna], 1);
    let why = ask(&mut anna, &mut server, 0).expect("not refused while moving");
    assert!(why.contains("Stop"), "{why}");
    // No such point.
    let why = ask(&mut anna, &mut server, 7).expect("not refused for no point");
    assert!(why.contains("no such"), "{why}");
    // Stopped again, in the hunt's lobby on its marker.
    teleport(&mut anna, |car| {
        car.body.velocity = Vec3::ZERO;
        car.body.position = Vec3::new(0.0, car.body.position.y, 0.0);
    });
    run(&mut [&mut server, &mut anna], 30);
    act(&mut anna, Action::Enter(0));
    run(&mut [&mut server, &mut anna], 10);
    assert!(round(&anna).is_some(), "not in the lobby");
    let why = ask(&mut anna, &mut server, 0).expect("not refused in an event");
    assert!(why.contains("event"), "{why}");
    assert_eq!(notice(&anna), None, "the server has the car");
    // Out of it, it goes.
    act(&mut anna, Action::Leave);
    run(&mut [&mut server, &mut anna], 10);
    assert_eq!(ask(&mut anna, &mut server, 0), None);
    run(&mut [&mut server, &mut anna], 20);
    assert!(notice(&anna).is_some_and(|n| n.contains("Faraway")));
}

/// Anna's game with the quick travel window's side of it, once she's in.
fn traveller(listener: &LoopbackListener, server: &mut App) -> App {
    use crate::menu::travel::{QuickTravel, follow};
    let mut anna = player(listener, "Anna", 0.0);
    anna.init_resource::<QuickTravel>()
        .add_systems(Update, follow);
    run(&mut [server, &mut anna], 60);
    anna
}

/// Chooses the travel point in the window.
fn choose(anna: &mut App) {
    use crate::menu::travel::QuickTravel;
    let world = anna.world_mut();
    world.resource_scope(|world, mut travel: Mut<QuickTravel>| {
        travel.ask(&mut world.resource_mut::<Connection>(), 0);
    });
}

/// Runs until she's in the air, then until she's down again: how long that took (s).
fn fly(server: &mut App, anna: &mut App) -> f32 {
    let mut frames = 0;
    while notice(anna).is_none() {
        run(&mut [server, anna], 1);
        frames += 1;
        assert!(frames < 60, "not taken up");
    }
    while notice(anna).is_some() {
        run(&mut [server, anna], 1);
        frames += 1;
        assert!(frames < 60 * 40, "still in the air");
    }
    frames as f32 * FRAME as f32
}

/// A point chosen twice before the server's word is one trip, and so is one asked for again
/// while the rocket flies: it lands as soon as it can, not only once it's tired of waiting for
/// the map (`flight::MOST_HOLD`).
#[test]
fn a_trip_asked_for_twice_still_lands() {
    let listener = LoopbackListener::default();
    let mut server = travel_server(&listener);
    let mut anna = traveller(&listener, &mut server);
    choose(&mut anna);
    anna.update();
    choose(&mut anna);
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(connection(&anna).trip, Some(FAR));
    // (Refused: the rocket has the car.)
    anna.world_mut().resource_mut::<Connection>().travel_to(0);
    run(&mut [&mut server, &mut anna], 5);
    assert!(refused(&anna).is_some());
    assert_eq!(connection(&anna).trip, Some(FAR));
    let took = fly(&mut server, &mut anna);
    assert!(took < TRIP + 0.3, "{took} s, {TRIP} s wanted");
    run(&mut [&mut server, &mut anna], 5);
    assert_eq!(connection(&anna).trip, None);
}

/// The window closed and opened again before the server takes the car: the trip is still
/// followed, and over once the car is set down (the map is fetched round the car again).
#[test]
fn a_trip_is_over_though_the_window_was_opened_again() {
    let listener = LoopbackListener::default();
    let mut server = travel_server(&listener);
    let mut anna = traveller(&listener, &mut server);
    choose(&mut anna);
    let mut travel = (anna.world_mut()).resource_mut::<crate::menu::travel::QuickTravel>();
    travel.open = false;
    travel.show();
    fly(&mut server, &mut anna);
    run(&mut [&mut server, &mut anna], 5);
    assert_eq!(connection(&anna).trip, None);
}
