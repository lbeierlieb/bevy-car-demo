//! Who sees whom, ping, who is let in, and how.

use super::*;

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
    let mut wanted = CarSpec::of(&CarSetup::factory(0, 1));
    let bonnet = (wanted.car.def(&catalogue).slots.iter())
        .position(|slot| slot.kind == Kind::Body(Panel::Bonnet))
        .unwrap();
    wanted.car.slots[bonnet] = None;
    (wanted.build, wanted.parts) = wanted.car.resolve(&catalogue).unwrap();
    put(&mut anna, &wanted);
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(CarSpec::of(&car(&mut anna).setup), wanted);
    server.world_mut().resource_mut::<Server>().trust_placements = false;
    put(&mut anna, &CarSpec::of(&CarSetup::factory(0, 0)));
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(CarSpec::of(&car(&mut anna).setup), wanted);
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
    teleport(&mut ben, |car| car.body.position.x = -300.0);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    let seen = remote(&mut anna);
    assert_eq!(seen.len(), 1);
    assert!(seen[0].2.is_some(), "with looks");
    // Far apart again: the proxy goes.
    teleport(&mut ben, |car| car.body.position.x = 480.0);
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
        teleport(&mut ben, |car| car.body.position.x = 100.0);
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
    assert_eq!(far[0].paint, CarSetup::factory(0, 0).build.paint);
    assert!(far[0].forward.distance(Vec2::NEG_Y) < 0.01, "{:?}", far[0]);
}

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
        Status::Refused("The server has another map".into())
    );
}

/// An old web page (an older protocol) is told to reload, whatever map it's on; a page
/// as new as the server on another map is told the server's map instead.
#[test]
fn a_stale_web_page_is_told_to_reload() {
    let listener = LoopbackListener::default();
    let mut server = map_server(&listener, Terrain::tiny_file(0), 100);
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
