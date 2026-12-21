use super::*;
use crate::car::{ServerDriven, Spectating};
use crate::net::server::Peer;

/// Whose game it is (their number).
fn you(app: &App) -> protocol::PlayerId {
    match connection(app).status {
        Status::Joined { you } => you,
        _ => panic!("not joined"),
    }
}

/// `name`'s player on the server.
fn peer<'a>(server: &'a mut App, name: &str) -> &'a Peer {
    let mut peers = server.world_mut().query::<&Peer>();
    (peers.iter(server.world()))
        .find(|peer| peer.name.as_deref() == Some(name))
        .expect("the player on the server")
}

fn follow(app: &mut App, player: Option<protocol::PlayerId>) {
    let mut connection = app.world_mut().resource_mut::<Connection>();
    crate::watching::watch(&mut connection, player);
}

fn notice(app: &App) -> String {
    (connection(app).watch_notice.clone()).map_or(String::new(), |(said, _)| said)
}

#[test]
fn a_player_watches_another_far_away_while_the_server_holds_their_car() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    let mut ben = player(&listener, "Ben", 2000.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let (ben_id, ben_car) = (you(&ben), connection(&ben).car.unwrap());
    // Too far to be sent to her.
    assert!(remote(&mut anna).iter().all(|(id, ..)| *id != ben_car));
    // Watching herself: refused.
    let anna_id = you(&anna);
    follow(&mut anna, Some(anna_id));
    run(&mut [&mut server, &mut anna, &mut ben], 10);
    assert!(connection(&anna).following.is_none());
    assert_eq!(notice(&anna), "That's you");

    // Anna floors it and starts watching Ben: the server holds her car (not a ghost), and
    // she gets the cars around his.
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(1.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let rolling = peer(&mut server, "Anna")
        .shadow
        .car()
        .unwrap()
        .forward_speed()
        .abs();
    assert!(rolling > 3.0, "Anna doesn't drive off: {rolling}");
    follow(&mut anna, Some(ben_id));
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    let following = connection(&anna)
        .following
        .clone()
        .expect("Anna doesn't watch");
    assert_eq!((following.player, following.car), (ben_id, ben_car));
    assert_eq!(
        anna.world().resource::<Spectating>().0,
        Some(crate::car::Taken::Held)
    );
    let seen = remote(&mut anna);
    let his = seen
        .iter()
        .find(|(id, ..)| *id == ben_car)
        .expect("she doesn't see his car");
    assert!(
        his.1.distance(Vec3::new(2000.0, 0.0, 0.0)) < 5.0,
        "{}",
        his.1
    );
    assert_eq!(
        connection(&ben)
            .watchers
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [you(&anna)]
    );
    assert_eq!(notice(&ben), "Anna is watching you");
    let driven = (anna.world_mut())
        .query_filtered::<(), (With<Car>, With<ServerDriven>)>()
        .iter(anna.world())
        .count();
    assert_eq!(driven, 1, "her game still drives her car");
    // Her car brakes to a stop and parks, gas or not, and stays solid.
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    let anna_peer = peer(&mut server, "Anna");
    assert!(anna_peer.shadow.held() && !anna_peer.ghost);
    let car = anna_peer.shadow.car().unwrap();
    assert!(car.forward_speed().abs() < 0.1 && car.parking_brake);

    // Back to her car: hers to drive again, from where the server has it.
    follow(&mut anna, None);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert!(connection(&anna).following.is_none());
    assert_eq!(anna.world().resource::<Spectating>().0, None);
    assert!(!peer(&mut server, "Anna").shadow.held());
    assert!(connection(&ben).watchers.is_empty());
    assert_eq!(notice(&ben), "Anna stopped watching you");
    let there = on_server(&mut server, "Anna").unwrap();
    assert!(car_position(&mut anna).distance(there) < 1.0);

    // Watching again, until Ben leaves: over, and her car is hers.
    follow(&mut anna, Some(ben_id));
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert!(connection(&anna).following.is_some());
    ben.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server, &mut anna], 120);
    assert!(connection(&anna).following.is_none());
    assert_eq!(notice(&anna), "The player you watched isn't here any more");
    assert!(!peer(&mut server, "Anna").shadow.held());
}

fn car_position(app: &mut App) -> Vec3 {
    car(app).body.position
}

#[test]
fn a_watched_car_is_shown_a_little_late_and_never_corrected() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = driver_at(&listener, "Ben", Vec2::new(2000.0, 0.0));
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let (ben_id, ben_car) = (you(&ben), connection(&ben).car.unwrap());
    follow(&mut anna, Some(ben_id));
    ben.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(0.6);
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    // Where Anna draws his car frame by frame, and how far behind the server's.
    let drawn = |anna: &mut App| {
        (anna.world_mut().query::<(&RemoteCar, &Transform)>())
            .iter(anna.world())
            .find(|(car, _)| car.id == ben_car)
            .map(|(_, transform)| transform.translation)
            .expect("she doesn't see his car")
    };
    let mut way = Vec::new();
    for _ in 0..120 {
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        let shown = drawn(&mut anna);
        let there = on_server(&mut server, "Ben").unwrap();
        let speed = peer(&mut server, "Ben")
            .shadow
            .car()
            .unwrap()
            .forward_speed();
        way.push((shown, there, speed));
    }
    let delay = connection(&anna).following.as_ref().unwrap().delay;
    let (shown, there, speed) = *way.last().unwrap();
    // (Behind the server's step by the delay, drawn carried on past it to the frame's
    // time: `car::Ahead`.)
    let ahead = anna.world().resource::<crate::car::Ahead>().time();
    let behind = shown.distance(there) / speed.abs() + ahead;
    println!("{speed:.1} m/s, shown {behind:.3} s behind the server, delay {delay:.3} s");
    assert!(speed.abs() > 5.0, "Ben doesn't drive: {speed}");
    assert!(
        (delay..delay + 0.1).contains(&f64::from(behind)),
        "{behind}"
    );
    // Smooth: from frame to frame it moves on as it went, never jumping.
    let worst = (way.windows(3))
        .map(|w| (w[2].0 - 2.0 * w[1].0 + w[0].0).length())
        .fold(0.0, f32::max);
    println!("the most its step changed in a frame: {worst:.4} m");
    assert!(worst < 0.01, "{worst}");
}
