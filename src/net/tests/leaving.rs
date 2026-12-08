//! Leaving the server (`client::Leave`: the central menu's Quit) and joining again,
//! several times, on a server and playing alone: nothing of the session is left.

use std::collections::BTreeMap;

use super::*;

/// Asks `app` to leave (as the menu does); it does at the start of its next frame.
fn leave(app: &mut App) {
    // (On the flat test ground the built-in map would come back: `home_again`.)
    if !app.world().contains_resource::<map_file::MapSources>() {
        app.insert_resource(map_file::MapSources {
            built_in: false,
            cache: None,
        });
    }
    let mut commands = app.world_mut().commands();
    client::leave(&mut commands);
    app.world_mut().flush();
}

/// Off the server, nothing of it is left in `app`: no connection, no car of ours or the
/// server's, the catalogue forgotten, the prediction as at the start.
fn nothing_left(app: &mut App) -> BTreeMap<String, usize> {
    let world = app.world_mut();
    assert!(!world.contains_resource::<Connection>());
    assert!(!world.contains_resource::<crate::catalogue::Current>());
    assert_eq!(world.query::<&Car>().iter(world).count(), 0, "our car left");
    assert_eq!(
        world.query::<&RemoteCar>().iter(world).count(),
        0,
        "cars left"
    );
    assert!(world.resource::<predict::Prediction>().is_fresh());
    client::census(world)
}

/// The same game as `player` makes, but never joined: what a game off any server has.
fn never_joined() -> BTreeMap<String, usize> {
    let listener = LoopbackListener::default();
    let mut app = player(&listener, "Anna", 0.0);
    app.world_mut().remove_resource::<Connection>();
    run(&mut [&mut app], 30);
    nothing_left(&mut app)
}

fn players_on(server: &mut App) -> usize {
    let world = server.world_mut();
    world.query::<&server::Peer>().iter(world).count()
}

/// Anna leaves a server with Ben on it and joins again, three times: each time her game
/// is as one that never joined (the same entities, kind by kind), the server lets her
/// go, and joined again she has her car and sees Ben's.
#[test]
fn leaving_and_joining_again_leaves_nothing_behind() {
    let fresh = never_joined();
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut ben = driver_at(&listener, "Ben", Vec2::new(-10.0, 0.0));
    let mut anna = driver_at(&listener, "Anna", Vec2::new(10.0, 0.0));
    let start = anna.world().resource::<PutCar>().0.clone();
    run(&mut [&mut server, &mut ben, &mut anna], 120);
    for round in 0..3 {
        assert!(joined(&anna).is_some(), "round {round}: joined");
        assert!(
            car(&mut anna).body.position.x > 5.0,
            "round {round}: her car"
        );
        assert_eq!(remote(&mut anna).len(), 1, "round {round}: Ben's car");
        assert_eq!(players_on(&mut server), 2);
        leave(&mut anna);
        run(&mut [&mut server, &mut ben, &mut anna], 1);
        // Gone at once, in the frame after it was asked.
        let left = nothing_left(&mut anna);
        run(&mut [&mut server, &mut ben, &mut anna], 30);
        assert_eq!(nothing_left(&mut anna), left, "round {round}: came back");
        assert_eq!(
            left, fresh,
            "round {round}: not as a game that never joined"
        );
        assert_eq!(
            players_on(&mut server),
            1,
            "round {round}: still on the server"
        );
        // Ben sees no car of hers any more.
        assert!(remote(&mut ben).is_empty(), "round {round}");
        // And in again.
        let connection = Connection::new(listener.connect(), "Anna", &Terrain::flat());
        anna.insert_resource(connection)
            .insert_resource(PutCar(start.clone()));
        run(&mut [&mut server, &mut ben, &mut anna], 120);
    }
    assert!(joined(&anna).is_some());
    assert_eq!(remote(&mut anna).len(), 1);
}

/// Leaving while joining (the start menu's Cancel) and after the server refused us
/// (Back) goes the same way.
#[test]
fn leaving_before_joined_leaves_nothing_behind() {
    let fresh = never_joined();
    let listener = LoopbackListener::default();
    let mut anna = player(&listener, "Anna", 0.0);
    // No server yet: joining.
    run(&mut [&mut anna], 5);
    assert!(matches!(connection(&anna).status, Status::Joining));
    leave(&mut anna);
    run(&mut [&mut anna], 30);
    assert_eq!(nothing_left(&mut anna), fresh);
}

/// Playing alone, leaving and playing alone again, three times: the game's own server
/// stops each time (its thread ends, having saved the car), and the next one gives a
/// car again.
#[test]
fn playing_alone_again_and_again() {
    let terrain = Terrain::baked();
    let mut anna = player_facing(local::start(0), "Anna", (Vec2::ZERO, 0.0), terrain.clone());
    let mut left = None;
    for round in 0..3 {
        // The game's own server runs in real time.
        let started = std::time::Instant::now();
        while anna.world_mut().query::<&Car>().iter(anna.world()).count() == 0 {
            assert!(started.elapsed().as_secs() < 60, "round {round}: no car");
            run(&mut [&mut anna], 1);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(joined(&anna).is_some());
        assert_eq!(local::running(), 1, "round {round}");
        assert!(
            anna.world()
                .contains_resource::<crate::catalogue::Current>()
        );
        leave(&mut anna);
        run(&mut [&mut anna], 1);
        // Dropping the link waited for the server to stop.
        assert_eq!(local::running(), 0, "round {round}: still running");
        run(&mut [&mut anna], 30);
        let kinds = nothing_left(&mut anna);
        assert_eq!(left.get_or_insert(kinds.clone()), &kinds, "round {round}");
        let connection = Connection::new(local::start(0), "Anna", &terrain);
        anna.insert_resource(connection);
    }
    leave(&mut anna);
    run(&mut [&mut anna], 1);
    assert_eq!(local::running(), 0);
}

/// Off a server on another map than the built-in one, the built-in map comes back (read
/// on a thread), as the game starts; not while joining another server by then.
#[test]
fn home_again() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 60);
    assert!(joined(&anna).is_some());
    let flat = anna.world().resource::<Terrain>().fingerprint;
    // Gone at once and joining again: the flat ground stays.
    anna.insert_resource(map_file::MapSources::default());
    leave(&mut anna);
    run(&mut [&mut server, &mut anna], 1);
    let connection = Connection::new(listener.connect(), "Anna", &Terrain::flat());
    anna.insert_resource(connection);
    let started = std::time::Instant::now();
    while anna.world().contains_resource::<map_file::Homecoming>() {
        assert!(started.elapsed().as_secs() < 60, "never read");
        run(&mut [&mut server, &mut anna], 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    run(&mut [&mut server, &mut anna], 5);
    assert_eq!(anna.world().resource::<Terrain>().fingerprint, flat);
    assert!(joined(&anna).is_some());
    // Left for good: Gerach.
    leave(&mut anna);
    let started = std::time::Instant::now();
    while anna.world().resource::<Terrain>().fingerprint == flat {
        assert!(
            started.elapsed().as_secs() < 60,
            "not back on the built-in map"
        );
        run(&mut [&mut anna], 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    let built_in = crate::terrain::fingerprint(&Terrain::built_in());
    assert_eq!(anna.world().resource::<Terrain>().fingerprint, built_in);
}
