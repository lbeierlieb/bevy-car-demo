//! Quick travel: the server flies a player's car to a travel point, or says why not.

use super::*;
use crate::car::Spectating;
use crate::heli::rescue::{CRUISE_ACCELERATION, CRUISE_SPEED};
use crate::heli::travel::TravelPoint;

/// The one travel point of the tests' server: 1 km east of the start, facing east.
const FAR: Vec2 = Vec2::new(1000.0, 0.0);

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

/// Anna, stopped, asks to go to the travel point: the rescue helicopter flies her car
/// there (Ben sees it carried, scripted, and the helicopter), at `CRUISE_SPEED` across
/// (the time across is the distance at that speed, and speeding up and slowing down),
/// and sets it down on the point facing its way, in neutral with the parking brake on.
/// Asked again while it flies, she's told it has her car already.
#[test]
fn quick_travel_flies_the_car_to_the_point_for_everyone_to_see() {
    let listener = LoopbackListener::default();
    let mut server = travel_server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 30.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    assert_eq!(connection(&anna).travel.len(), 1, "told where travel goes");
    let start = on_server(&mut server, "Anna").unwrap();
    anna.world_mut().resource_mut::<Connection>().travel_to(0);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert_eq!(refused(&anna), None);
    let told = notice(&anna).expect("no notice");
    assert!(told.starts_with("Flying to Faraway\nLanding in "), "{told}");
    // Ben sees her car carried by the helicopter.
    let carried = |app: &mut App| {
        (app.world_mut().query::<&RemoteCar>())
            .iter(app.world())
            .any(|car| {
                car.latest()
                    .is_some_and(|state| state.scripted && state.heli.is_some())
            })
    };
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    assert!(carried(&mut ben), "Ben doesn't see her carried");
    // Asked again: it has her car already.
    anna.world_mut().resource_mut::<Connection>().travel_to(0);
    run(&mut [&mut server, &mut anna, &mut ben], 5);
    let why = refused(&anna).expect("not refused");
    assert!(why.contains("already"), "{why}");
    // The server's car across: when it left its place and when it got over the point.
    let (mut left, mut came, mut frames) = (None, None, 150);
    let mut fastest = 0.0f32;
    let mut last = start;
    while notice(&anna).is_some() {
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        frames += 1;
        let at = on_server(&mut server, "Anna").unwrap();
        fastest = fastest.max(at.xz().distance(last.xz()) / FRAME as f32);
        last = at;
        if left.is_none() && at.xz().distance(start.xz()) > 0.5 {
            left = Some(frames);
        }
        if came.is_none() && at.xz().distance(FAR) < 0.5 {
            came = Some(frames);
        }
        assert!(frames < 60 * 120, "never set down");
    }
    let across = (came.unwrap() - left.unwrap()) as f32 * FRAME as f32;
    let distance = FAR.distance(start.xz());
    // (Less the first and last half metre, flown speeding up and slowing down.)
    let ends = 2.0 * (2.0 * 0.5 / CRUISE_ACCELERATION).sqrt();
    let wanted = distance / CRUISE_SPEED + CRUISE_SPEED / CRUISE_ACCELERATION - ends;
    println!("{across:.2} s across {distance:.0} m ({wanted:.2} s wanted), {fastest:.1} m/s");
    assert!(
        (across - wanted).abs() < 0.1,
        "{across} s across, {wanted} s wanted"
    );
    assert!(fastest < CRUISE_SPEED + 2.0, "{fastest} m/s");
    // Set down: on the point facing east, in neutral with the parking brake on, here as
    // on the server.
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
