//! Leaving the server (`client::Leave`: the central menu's Quit) and joining again,
//! several times: nothing of the session is left.

use std::collections::BTreeMap;

use super::*;

/// Asks `app` to leave (as the menu does); it does at the start of its next frame.
fn leave(app: &mut App) {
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
            .insert_resource(Placing::at(Vec2::new(10.0, 0.0), 0.0));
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

/// The directions' destination: put on the maps with its line, hidden while an event has marks of
/// its own there and back after it, gone with the server.
#[test]
fn directions_go_with_the_server_and_hide_in_events() {
    use crate::map::{Directions, DirectionsPlugin, MapClicked, MapLine, MapLines, MapMarks};
    use crate::map::{MapTargets, MapView};
    let road = |terrain: Terrain| {
        let points = (0..41).map(|i| Vec2::new(-200.0 + i as f32 * 10.0, 0.0));
        let class = crate::terrain::RoadClass::Tertiary;
        terrain.with_road(points.collect(), 6.0, class, (2, 0))
    };
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    server.insert_resource(road(Terrain::flat()));
    let at = Vec2::new(-100.0, 0.0);
    let mut anna = player_on(&listener, "Anna", at, road(Terrain::flat()));
    anna.add_plugins(DirectionsPlugin)
        .add_message::<MapClicked>()
        .init_resource::<MapView>()
        .init_resource::<MapMarks>()
        .init_resource::<MapLines>()
        .init_resource::<MapTargets>();
    let click = |app: &mut App, at: Vec2| {
        app.world_mut().write_message(MapClicked(at));
    };
    let lines = |app: &App| {
        let lines = &app.world().resource::<MapLines>().0;
        lines.get("directions").map_or(0, Vec::len)
    };
    let shown = |app: &App| app.world().resource::<Directions>().shown().is_some();
    // Not before there's a server.
    click(&mut anna, Vec2::new(150.0, 0.0));
    run(&mut [&mut anna], 3);
    assert!(!shown(&anna));
    run(&mut [&mut server, &mut anna], 120);
    assert!(joined(&anna).is_some());
    click(&mut anna, Vec2::new(150.0, 0.0));
    let waited = std::time::Instant::now();
    while lines(&anna) == 0 {
        run(&mut [&mut server, &mut anna], 1);
        assert!(waited.elapsed().as_secs() < 60, "no way drawn");
        std::thread::sleep(Duration::from_millis(1));
    }
    let (_, far) = anna.world().resource::<Directions>().shown().unwrap();
    assert_eq!(far, "250 m");
    let marks = |app: &App| {
        let world = app.world();
        let mark = world.resource::<MapMarks>().0.contains_key("directions");
        let target = world.resource::<MapTargets>().0.contains_key("directions");
        assert_eq!(mark, target);
        mark
    };
    assert!(marks(&anna));
    // A race's route.
    let route = MapLine::new(vec![Vec2::ZERO, Vec2::X], [0; 3], 1.0);
    let put = |app: &mut App, list| {
        let mut lines = app.world_mut().resource_mut::<MapLines>();
        lines.0.insert(crate::events::objects::MAP_KEY, list);
    };
    put(&mut anna, vec![route]);
    run(&mut [&mut server, &mut anna], 2);
    assert!(!shown(&anna) && !marks(&anna) && lines(&anna) == 0);
    click(&mut anna, Vec2::new(-150.0, 0.0));
    run(&mut [&mut server, &mut anna], 2);
    put(&mut anna, Vec::new());
    run(&mut [&mut server, &mut anna], 2);
    assert!(shown(&anna) && marks(&anna) && lines(&anna) > 0);
    let (_, far) = anna.world().resource::<Directions>().shown().unwrap();
    assert_eq!(far, "250 m", "no other set meanwhile");
    leave(&mut anna);
    run(&mut [&mut server, &mut anna], 2);
    assert!(!shown(&anna) && !marks(&anna) && lines(&anna) == 0);
}
