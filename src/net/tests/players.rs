//! Who sees whom, ping, who is let in, and how.

use super::*;

/// Two of one name asked for: the second is told the name the others see it under, which its own
/// menu shows.
#[test]
fn a_player_is_told_the_name_it_goes_by() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut first = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut first], 60);
    let mut second = player(&listener, "Anna", 8.0);
    run(&mut [&mut server, &mut first, &mut second], 60);
    assert_eq!(connection(&first).name, "Anna");
    assert_eq!(connection(&second).name, "Anna 2");
}

/// A whole car put on a player's (`ToServer::PutSpec`, how the screenshots dress a
/// car): a server that trusts placements builds it, even one no shop would (no
/// bonnet); any other server ignores it.
#[test]
fn only_a_trusting_server_builds_a_car_put_whole() {
    use crate::items::{Kind, Panel};
    use crate::spec::CarSpec;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 60);
    let put = |anna: &mut App, spec: &CarSpec| {
        let spec = Box::new(spec.clone());
        (anna.world_mut().resource_mut::<Connection>()).say(&protocol::ToServer::PutSpec { spec });
    };
    let catalogue = crate::catalogue::builtin();
    let mut wanted = CarSpec::of(&CarSetup::named("vireo.2-0"));
    let bonnet = (wanted.car.def(&catalogue).slots.iter())
        .position(|slot| slot.kind == Kind::Body(Panel::Bonnet))
        .unwrap();
    wanted.car.slots[bonnet] = None;
    (wanted.build, wanted.parts) = wanted.car.resolve(&catalogue).unwrap();
    put(&mut anna, &wanted);
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(CarSpec::of(&car(&mut anna).setup), wanted);
    server.world_mut().resource_mut::<Server>().trust_placements = false;
    put(&mut anna, &CarSpec::of(&CarSetup::named("vireo.1-6")));
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(CarSpec::of(&car(&mut anna).setup), wanted);
}

/// A car bought away from a car dealer (how the screenshots get a car): a server that
/// trusts placements sells it; any other says where cars are bought, by its own switch.
#[test]
fn only_a_trusting_server_sells_a_car_away_from_a_dealer() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 60);
    let buy = |anna: &mut App| {
        let buy = protocol::ToServer::Buy {
            trim: 1,
            trade_in: false,
        };
        anna.world_mut().resource_mut::<Connection>().say(&buy);
    };
    server.world_mut().resource_mut::<Server>().trust_placements = false;
    buy(&mut anna);
    run(&mut [&mut server, &mut anna], 60);
    let refused = connection(&anna)
        .refused
        .as_ref()
        .map(|(why, _)| why.as_str());
    assert_eq!(refused, Some("Cars are bought at car dealers"));
    assert!(connection(&anna).owned.cars.is_empty());
    server.world_mut().resource_mut::<Server>().trust_placements = true;
    buy(&mut anna);
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(connection(&anna).refused, None);
    assert_eq!(connection(&anna).owned.cars.len(), 1, "the car she drove");
}

/// Names are checked on a server without accounts too: an empty one, one too long or with control
/// characters isn't let in; one somebody has already (whatever the case) is, by a name told apart.
#[test]
fn names_are_checked_without_accounts() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let long = "x".repeat(200);
    for name in ["  ", "An\nna", long.as_str()] {
        let mut anna = player(&listener, name, 0.0);
        run(&mut [&mut server, &mut anna], 30);
        let status = &connection(&anna).status;
        assert!(matches!(status, Status::Refused(_)), "{name:?}: {status:?}");
    }
    let longest = "y".repeat(24);
    let mut players = Vec::new();
    for name in [" Anna ", "anna", "ANNA", &longest, &longest] {
        let mut app = player(&listener, name, 0.0);
        run(&mut [&mut server, &mut app], 30);
        assert!(joined(&app).is_some(), "{:?}", connection(&app).status);
        players.push(app);
    }
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let mut names: Vec<(u32, String)> = (peers.iter(server.world()))
        .filter_map(|peer| Some((peer.id, peer.name.clone()?)))
        .collect();
    names.sort();
    let names: Vec<String> = names.into_iter().map(|(_, name)| name).collect();
    let last = format!("{} 2", "y".repeat(22));
    assert_eq!(names, ["Anna", "anna 2", "ANNA 3", &longest, &last]);
    let told = |player: &App| {
        let mut lines = connection(player).chat.iter();
        lines.any(|line| line.text.contains("you're anna 2"))
    };
    assert!(told(&players[1]) && !told(&players[0]));
}

#[test]
fn addresses_become_urls() {
    assert_eq!(url("cars.example.org"), "https://cars.example.org:4433");
    assert_eq!(
        url(" cars.example.org:5000 "),
        "https://cars.example.org:5000"
    );
    assert_eq!(
        url("https://cars.example.org/"),
        "https://cars.example.org:4433"
    );
    assert_eq!(url("127.0.0.1:47433"), "https://127.0.0.1:47433");
    assert_eq!(url("[::1]:5000"), "https://[::1]:5000");
    assert_eq!(url("[::1]"), "https://[::1]:4433");
}

#[test]
fn everyone_hears_everyones_ping() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 100.0);
    // Every two seconds.
    run(&mut [&mut server, &mut anna, &mut ben], 150);
    for app in [&anna, &ben] {
        let mut pings: Vec<_> = connection(app)
            .pings
            .iter()
            .map(|(&id, &ms)| (id, ms))
            .collect();
        pings.sort();
        assert_eq!(
            pings,
            [(1, 0), (2, 0)],
            "theirs and our own (in memory: none)"
        );
    }
}

#[test]
fn players_far_apart_see_each_other_once_near() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", -480.0);
    let mut ben = player(&listener, "Ben", 480.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    assert_eq!(connection(&anna).players.len(), 1, "knows who's there");
    assert!(remote(&mut anna).is_empty() && remote(&mut ben).is_empty());
    teleport(&mut ben, move |car| car.body.position.x = -300.0);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    let seen = remote(&mut anna);
    assert_eq!(seen.len(), 1);
    assert!(seen[0].2.is_some(), "with looks");
    // Far apart again: the proxy goes.
    teleport(&mut ben, move |car| car.body.position.x = 480.0);
    run(&mut [&mut server, &mut anna, &mut ben], 180);
    assert!(remote(&mut anna).is_empty());
}

#[test]
fn the_server_decides_who_is_on_the_map() {
    // Who Anna has on her map, with Ben 400 m away and then 100 m.
    let on_map = |map: MapPlayers| {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        server.world_mut().resource_mut::<Server>().map = map;
        let mut anna = player(&listener, "Anna", 0.0);
        let mut ben = player(&listener, "Ben", 400.0);
        run(&mut [&mut server, &mut anna, &mut ben], 90);
        let now = anna.world().resource::<Time<Real>>().elapsed_secs_f64();
        let far: Vec<_> = connection(&anna).on_map(now).collect();
        teleport(&mut ben, move |car| car.body.position.x = 100.0);
        run(&mut [&mut server, &mut anna, &mut ben], 90);
        let now = anna.world().resource::<Time<Real>>().elapsed_secs_f64();
        let near: Vec<_> = connection(&anna).on_map(now).collect();
        (far, near)
    };
    let (far, near) = on_map(MapPlayers::Nobody);
    assert!(far.is_empty() && near.is_empty());
    let (far, near) = on_map(MapPlayers::Near(200.0));
    assert!(far.is_empty());
    assert_eq!(near.len(), 1);
    assert!((near[0].position.x - 100.0).abs() < 1.0, "{:?}", near[0]);
    let (far, near) = on_map(MapPlayers::Everyone);
    assert_eq!(far.len(), 1);
    assert!((far[0].position.x - 400.0).abs() < 1.0, "{:?}", far[0]);
    assert_eq!(near.len(), 1);
    // Ben's paint, pointing his way (the factory car faces -z at yaw 0).
    assert_eq!(far[0].paint, CarSetup::named("vireo.1-6").build.paint);
    assert!(far[0].forward.distance(Vec2::NEG_Y) < 0.01, "{:?}", far[0]);
}

/// By a server without a map URL: the game can't get its map.
#[test]
fn a_player_on_another_map_is_refused() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut terrain = Terrain::flat();
    terrain.fingerprint = 42;
    let ben = Connection::new(listener.connect(), "Ben", &terrain);
    anna.world_mut().insert_resource(ben);
    run(&mut [&mut server, &mut anna], 10);
    assert_eq!(
        connection(&anna).status,
        Status::Refused(server::NO_MAP_URL.into())
    );
}

/// An old web page (an older protocol) is told to reload, whatever map it's on; a page
/// as new as the server on another map is told the server's map instead.
#[test]
fn a_stale_web_page_is_told_to_reload() {
    let listener = LoopbackListener::default();
    let mut server = map_server(&listener, Terrain::tiny_file(0));
    let answer = |server: &mut App, protocol: u32| {
        use link::Link;
        let mut page = listener.connect_from_browser();
        let hello = protocol::ToServer::Hello {
            protocol,
            map: 0,
            name: "Ben".into(),
            password: String::new(),
        };
        page.send(true, wire::encode(&hello));
        run(&mut [server], 3);
        let answer = page.receive().expect("an answer");
        wire::decode_with::<protocol::ToClient>(&answer, None).expect("readable")
    };
    let protocol::ToClient::Refused(why) = answer(&mut server, protocol::PROTOCOL - 1) else {
        panic!("not refused");
    };
    assert!(why.starts_with("Press Ctrl+F5"), "{why}");
    let told = answer(&mut server, protocol::PROTOCOL);
    assert!(matches!(told, protocol::ToClient::MapIs { .. }), "{told:?}");
}

/// A new player's car (the start car) comes with half a tank, here and on the server.
#[test]
fn a_new_car_comes_with_half_a_tank() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // A player the test doesn't place (`player` does): the car as the server starts it.
    let terrain = Terrain::flat();
    let connection = Connection::new(listener.connect(), "Anna", &terrain);
    let mut anna = app_on(terrain);
    anna.add_systems(Update, crate::looks::show_cars)
        .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
        .init_resource::<crate::input::WheelInput>()
        .init_resource::<Placing>()
        .insert_resource(connection);
    run(&mut [&mut server, &mut anna], 120);
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peer = peers.single(server.world()).unwrap();
    let theirs = peer.shadow.car().expect("Anna's car on the server");
    let half = theirs.setup.tank.litres / 2.0;
    let theirs = theirs.fuel.litres();
    assert!((theirs - half).abs() < 0.05, "{theirs} L on the server");
    let ours = car(&mut anna).fuel.litres();
    assert!((ours - half).abs() < 0.05, "{ours} L here");
}

/// A server on the tiny map `file` (`Terrain::tiny_file`), its split files at `/map`.
fn map_server(listener: &LoopbackListener, file: Vec<u8>) -> App {
    let mut app = app_on(Terrain::parse(&file).unwrap());
    let mut server = Server::new(listener.clone())
        .with_spawn(Spawn {
            at: Vec2::ZERO,
            heading: None,
        })
        .with_map_url("/map");
    server.trust_placements = true;
    app.add_plugins(ServerPlugin).insert_resource(server);
    app
}
