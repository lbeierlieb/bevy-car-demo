//! Hard crashes switching the engine off (`sim::impact`), as a player's game predicts them
//! and the server decides.

use super::*;
use crate::car::{Button, Presses, Spectating};
use crate::input::WheelInput;
use crate::physics::collision::{Obstacles, Upright};

/// Flat ground with a wall across the road 60 m ahead of the start.
fn walled() -> Terrain {
    let mut terrain = Terrain::flat();
    let wall = Upright {
        center: Vec2::new(0.0, -60.0),
        half: Vec2::new(20.0, 0.5),
        bottom: -0.5,
        top: 6.0,
        angle: 0.0,
    };
    terrain.obstacles = Obstacles::new(vec![wall], 8.0);
    terrain
}

/// `name`'s car on the server.
fn theirs(server: &mut App, name: &str) -> Car {
    let mut peers = server.world_mut().query::<&server::Peer>();
    let peer = (peers.iter(server.world())).find(|peer| peer.name.as_deref() == Some(name));
    let car = peer.and_then(|peer| peer.shadow.latest());
    car.expect("their car").clone()
}

/// How often the server's word was another than what `app` reckoned.
fn corrected(app: &App) -> usize {
    let prediction = app.world().resource::<predict::Prediction>();
    prediction.corrections().0
}

/// Anna, some way from the server, drives into a house: her game switches the engine off as
/// the server does, with nothing to correct. A rescue sets the car down with it off, and
/// her ignition starts it again.
#[test]
fn a_crash_into_a_house_is_predicted_and_outlasts_a_rescue() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    *server.world_mut().resource_mut::<Terrain>() = walled();
    let slow = Slow::new(listener.connect(), 3);
    let mut anna = player_over(slow, "Anna", Vec2::ZERO, walled());
    run(&mut [&mut server, &mut anna], 120);
    teleport(&mut anna, |car| {
        car.drivetrain.neutral();
        car.rolling(15.0);
    });
    run(&mut [&mut server, &mut anna], 40);
    let before = corrected(&anna);
    let mut off = None;
    for frame in 0..400 {
        run(&mut [&mut server, &mut anna], 1);
        if car(&mut anna).impact.cut {
            off.get_or_insert(frame);
        }
    }
    let ours = car(&mut anna).clone();
    let there = theirs(&mut server, "Anna");
    println!(
        "off {off:?} frames on, {} corrections",
        corrected(&anna) - before
    );
    assert!(there.impact.cut && !there.drivetrain.running);
    assert!(ours.impact.cut && !ours.drivetrain.running);
    assert!(ours.drivetrain.switched_off() && there.drivetrain.switched_off());
    assert!(ours.body.position.distance(there.body.position) < 0.01);
    assert_eq!(corrected(&anna), before, "her game reckoned it otherwise");
    // The rescue leaves it off.
    (anna.world_mut().resource_mut::<Presses>().counters).press(Button::Reset);
    let carried = |anna: &App| anna.world().resource::<Spectating>().notice().is_some();
    let mut flown = 0;
    for _ in 0..60 * 60 {
        run(&mut [&mut server, &mut anna], 1);
        flown += usize::from(carried(&anna));
        if flown > 0 && !carried(&anna) {
            break;
        }
    }
    assert!(flown > 0 && !carried(&anna), "{flown} frames flown");
    run(&mut [&mut server, &mut anna], 60);
    for car in [car(&mut anna).clone(), theirs(&mut server, "Anna")] {
        assert!(!car.drivetrain.running && car.impact.cut);
    }
    // The ignition starts it.
    anna.world_mut().resource_mut::<WheelInput>().ignition_held = true;
    run(&mut [&mut server, &mut anna], 120);
    anna.world_mut().resource_mut::<WheelInput>().ignition_held = false;
    run(&mut [&mut server, &mut anna], 60);
    for car in [car(&mut anna).clone(), theirs(&mut server, "Anna")] {
        assert!(car.drivetrain.running && !car.impact.cut);
    }
}

/// Anna drives into Ben's standing car: hers goes off, his runs on, in both games as on
/// the server.
#[test]
fn a_rammed_player_keeps_their_engine() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver_at(&listener, "Anna", Vec2::new(0.0, 30.0));
    let mut ben = driver(&listener, "Ben");
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    for app in [&mut anna, &mut ben] {
        teleport(app, |car| car.drivetrain.neutral());
    }
    teleport(&mut anna, |car| car.rolling(22.0));
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    let cut = |car: &Car| (car.impact.cut, car.drivetrain.running);
    assert_eq!(cut(&theirs(&mut server, "Anna")), (true, false));
    assert_eq!(cut(&car(&mut anna)), (true, false));
    assert_eq!(cut(&theirs(&mut server, "Ben")), (false, true));
    assert_eq!(cut(&car(&mut ben)), (false, true));
}
