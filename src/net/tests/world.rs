//! Chat, joining and leaving, cars pushing off each other, ghosts, traffic, realms.

use super::*;

#[test]
fn a_player_who_leaves_is_gone_for_the_others() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 50.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    assert_eq!(remote(&mut anna).len(), 1);
    ben.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server, &mut anna], 5);
    assert!(connection(&anna).players.is_empty());
    assert!(remote(&mut anna).is_empty());
}

/// A player's chat as "who: what" lines ("· what" for the server's).
fn chat(app: &App) -> Vec<String> {
    (connection(app).chat.iter())
        .map(|line| match &line.from {
            Some(name) => format!("{name}: {}", line.text),
            None => format!("· {}", line.text),
        })
        .collect()
}

#[test]
fn players_chat_with_everyone() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 10);
    let mut ben = player(&listener, "Ben", 900.0);
    run(&mut [&mut server, &mut anna, &mut ben], 10);
    assert!(connection(&anna).chat_on);
    let anna_writes = |app: &mut App, text: &str| {
        app.world_mut().resource_mut::<Connection>().write(text);
    };
    anna_writes(&mut anna, "  Hello\nBen  ");
    anna_writes(&mut anna, " \t ");
    anna_writes(&mut anna, &"x".repeat(300));
    run(&mut [&mut server, &mut anna, &mut ben], 5);
    let long = format!("Anna: {}", "x".repeat(protocol::CHAT_LENGTH));
    assert_eq!(chat(&anna), ["· Ben joined", "Anna: Hello Ben", &long]);
    assert_eq!(chat(&ben), ["Anna: Hello Ben", &long], "far away too");
    // Too many at once: the rest is held back, with a word to the writer.
    for i in 0..6 {
        anna_writes(&mut anna, &format!("{i}"));
    }
    run(&mut [&mut server, &mut anna, &mut ben], 5);
    assert_eq!(chat(&ben).len(), 2 + 3);
    assert_eq!(
        chat(&anna).last().unwrap(),
        "· Not so fast: wait a few seconds"
    );
    ben.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server, &mut anna], 5);
    assert_eq!(chat(&anna).last().unwrap(), "· Ben left");
}

#[test]
fn a_server_without_chat_passes_none_on() {
    let listener = LoopbackListener::default();
    let mut server = app();
    server
        .add_plugins(ServerPlugin)
        .insert_resource(Server::new(listener.clone()).with_chat(false));
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 50.0);
    run(&mut [&mut server, &mut anna, &mut ben], 10);
    assert!(!connection(&anna).chat_on);
    anna.world_mut().resource_mut::<Connection>().write("Hello");
    run(&mut [&mut server, &mut anna, &mut ben], 5);
    assert!(chat(&anna).is_empty() && chat(&ben).is_empty());
}

#[test]
fn a_server_without_name_tags_shows_no_names() {
    let listener = LoopbackListener::default();
    let mut server = app();
    server
        .add_plugins(ServerPlugin)
        .insert_resource(Server::new(listener.clone()).with_name_tags(false));
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 50.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let seen = remote(&mut anna);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].3, None, "Ben's car shows no name");
    assert_eq!(
        connection(&anna).players.values().collect::<Vec<_>>(),
        ["Ben"],
        "he's still in the players' list"
    );
}

/// The players are told every marker's place and heading as the lists have them, and the
/// server's markers (where it makes cars ghosts, keeps spawns clear) are those places.
#[test]
fn a_joining_player_is_told_the_shops_and_events() {
    let listener = LoopbackListener::default();
    let spawn = Spawn::parse("100 -200 90").unwrap();
    let shops = crate::shops::parse(
        "gas 10.5 20 123.4 Pumps\ndyno -5 7 -10 Rollers",
        &crate::catalogue::builtin(),
    )
    .unwrap();
    let events = crate::events::parse("hunt 30 40.2 271.5 Hunt").unwrap();
    let mut server = app();
    server.add_plugins(ServerPlugin).insert_resource(
        Server::new(listener.clone())
            .with_shops(shops.clone())
            .with_events(events.clone())
            .with_spawn(spawn),
    );
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 10);
    assert_eq!(connection(&anna).shops, shops);
    let listed: Vec<_> = events.iter().map(crate::events::Event::listed).collect();
    assert_eq!(connection(&anna).events, listed);
    let told = connection(&anna);
    let headings: Vec<f32> = (told.shops.iter().map(|s| s.heading))
        .chain(told.events.iter().map(|e| e.heading))
        .collect();
    assert_eq!(headings, [123.4, 350.0, 271.5]);
    let places: Vec<Vec2> = (told.shops.iter().map(|s| s.at))
        .chain(told.events.iter().map(|e| e.at))
        .collect();
    assert_eq!(
        places,
        [
            Vec2::new(10.5, 20.0),
            Vec2::new(-5.0, 7.0),
            Vec2::new(30.0, 40.2)
        ]
    );
    assert_eq!(server.world().resource::<Server>().marker_points(), places);
}

#[test]
fn the_server_tells_who_joined_and_left() {
    #[derive(Resource, Default)]
    struct Told(Vec<(String, bool, usize)>);
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    server.init_resource::<Told>().add_systems(
        Update,
        |mut presence: MessageReader<Presence>, mut told: ResMut<Told>| {
            for p in presence.read() {
                told.0.push((p.name.clone(), p.joined, p.players));
            }
        },
    );
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 50.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    ben.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server, &mut anna], 5);
    let told = &server.world().resource::<Told>().0;
    let mut joined: Vec<_> = told[..2].to_vec();
    joined.sort();
    assert_eq!(joined[0].0, "Anna");
    assert_eq!(joined[1].0, "Ben");
    assert!(joined.iter().all(|(_, joined, _)| *joined));
    assert_eq!(told[2], ("Ben".to_string(), false, 1));
    assert_eq!(told.len(), 3);
}

#[test]
fn cars_that_overlap_each_push_themselves_off() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 30.0);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    // Ben's car is put right beside Anna's, overlapping it by half a metre.
    let width = 2.0 * Looks::of(&car(&mut anna).setup).hull.half.x;
    teleport(&mut ben, move |car| car.body.position.x = width - 0.5);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    // Pushed apart, each the other way, here and on the server.
    let (a, b) = (
        car(&mut anna).body.position.x,
        car(&mut ben).body.position.x,
    );
    println!("Anna at {a:.3} m, Ben at {b:.3} m");
    assert!(a < -0.05 && b > width - 0.45, "both pushed apart");
    let (a, b) = (
        on_server(&mut server, "Anna"),
        on_server(&mut server, "Ben"),
    );
    assert!(
        b.unwrap().x - a.unwrap().x >= width - 0.05,
        "apart on the server"
    );
}

/// A car whose driver is away (in a shop's room) is a ghost: overlapping cars don't
/// push each other, and it stays a ghost after until it overlaps nobody.
#[test]
fn ghosts_run_into_nothing_until_clear() {
    use crate::looks::Ghost;
    let ghosts = |app: &mut App| {
        (app.world_mut().query_filtered::<(), With<Ghost>>())
            .iter(app.world())
            .count()
    };
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 30.0);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    anna.insert_resource(WantsGhost(true));
    anna.insert_resource(crate::car::Away(true));
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    let width = 2.0 * Looks::of(&car(&mut anna).setup).hull.half.x;
    teleport(&mut ben, move |car| car.body.position.x = width - 0.5);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert_eq!(ghosts(&mut anna), 1, "Anna's car is a ghost");
    assert_eq!(ghosts(&mut ben), 1, "and Ben sees it as one");
    let (a, b) = (
        car(&mut anna).body.velocity.x,
        car(&mut ben).body.velocity.x,
    );
    assert!(a.abs() < 0.01 && b.abs() < 0.01, "nobody pushed: {a}, {b}");
    // Anna leaves the shop: still a ghost while overlapping Ben.
    anna.insert_resource(WantsGhost(false));
    anna.insert_resource(crate::car::Away(false));
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert_eq!(ghosts(&mut anna), 1, "still a ghost on top of Ben");
    // Ben drives off.
    teleport(&mut ben, move |car| car.body.position.x = 30.0);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert_eq!(ghosts(&mut anna), 0, "clear of Ben, no ghost");
    assert_eq!(ghosts(&mut ben), 0);
}

/// On a server, the traffic is the server's: a player sees its cars near them where
/// the server has them, sent like any car (looks or a rig, no name), and none of their
/// own.
#[test]
fn players_see_the_servers_traffic() {
    use crate::traffic::{TrafficCar, TrafficPlugin};
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    server
        .add_plugins((ServerPlugin, TrafficPlugin))
        .insert_resource(Server::new(listener.clone()));
    let terrain = Terrain::baked();
    let (spawn, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
    let mut anna = player_on(&listener, "Anna", spawn, terrain);
    run(&mut [&mut server, &mut anna], 120);
    // (A lorry or tractor has a rig in its looks' place.)
    let on_server: Vec<(u32, Vec3, Option<Looks>)> = (server.world_mut())
        .query::<(&TrafficCar, &Transform, Option<&Looks>)>()
        .iter(server.world())
        .map(|(car, at, looks)| (car.id, at.translation, looks.cloned()))
        .collect();
    let seen = remote(&mut anna);
    println!(
        "{} cars on the server, {} seen",
        on_server.len(),
        seen.len()
    );
    assert!(seen.len() >= 10, "{} seen", seen.len());
    let own = (anna.world_mut().query::<&TrafficCar>())
        .iter(anna.world())
        .count();
    assert_eq!(own, 0, "no traffic of her own");
    for (id, at, looks, tag) in &seen {
        let (_, there, factory) = on_server.iter().find(|(i, ..)| i == id).unwrap();
        assert!(at.distance(*there) < 5.0, "car {id} {at} is at {there}");
        assert_eq!(looks.as_ref(), factory.as_ref());
        assert_eq!(*tag, None);
    }
}

/// The server numbers the players' cars and the traffic with one counter, apart from
/// the players' own numbers.
#[test]
fn cars_are_numbered_apart_from_players() {
    use crate::traffic::TrafficPlugin;
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    server
        .add_plugins((ServerPlugin, TrafficPlugin))
        .insert_resource(Server::new(listener.clone()));
    let terrain = Terrain::baked();
    let (spawn, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
    let mut anna = player_on(&listener, "Anna", spawn, terrain);
    run(&mut [&mut server, &mut anna], 60);
    // Ben joins with traffic already numbered.
    let mut ben = player_on(
        &listener,
        "Ben",
        spawn + Vec2::new(0.0, 20.0),
        Terrain::baked(),
    );
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let ben_id = connection(&anna)
        .players
        .iter()
        .find(|(_, name)| *name == "Ben")
        .map(|(&id, _)| id)
        .unwrap();
    let seen = remote(&mut anna);
    let (bens_car, ..) = seen
        .iter()
        .find(|(.., tag)| tag.as_deref() == Some("Ben"))
        .unwrap();
    assert_ne!(*bens_car, ben_id, "his car's number isn't his");
    let mut ids: Vec<u32> = seen.iter().map(|(id, ..)| *id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), seen.len());
}

/// Puts the player called `name` into `realm` on the server.
pub(super) fn move_to_realm(server: &mut App, name: &str, realm: crate::traffic::Realm) {
    let entity = (server.world_mut().query::<(Entity, &server::Peer)>())
        .iter(server.world())
        .find(|(_, peer)| peer.name.as_deref() == Some(name))
        .map(|(entity, _)| entity)
        .unwrap();
    server.world_mut().entity_mut(entity).insert(realm);
}

/// Players in another realm see neither the others nor their traffic, nor their
/// chat; a realm without traffic has none.
#[test]
fn realms_see_only_themselves() {
    use crate::traffic::{Realm, Traffic, TrafficCar, TrafficPlugin};
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    server
        .add_plugins((ServerPlugin, TrafficPlugin))
        .insert_resource(Server::new(listener.clone()));
    let terrain = Terrain::baked();
    let (spawn, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
    let mut anna = player_on(&listener, "Anna", spawn, terrain);
    let mut ben = player_on(
        &listener,
        "Ben",
        spawn + Vec2::new(0.0, 20.0),
        Terrain::baked(),
    );
    let mut cleo = player_on(
        &listener,
        "Cleo",
        spawn + Vec2::new(0.0, -20.0),
        Terrain::baked(),
    );
    run(&mut [&mut server, &mut anna, &mut ben, &mut cleo], 20);
    let hunt = Realm(7);
    (server.world_mut().resource_mut::<Traffic>().realms).insert(hunt, 0);
    move_to_realm(&mut server, "Ben", hunt);
    move_to_realm(&mut server, "Cleo", hunt);
    run(&mut [&mut server, &mut anna, &mut ben, &mut cleo], 120);
    let tags = |app: &mut App| -> Vec<Option<String>> {
        remote(app).into_iter().map(|(.., tag)| tag).collect()
    };
    let annas = tags(&mut anna);
    assert!(annas.len() >= 10, "her traffic: {annas:?}");
    assert!(
        annas.iter().all(Option::is_none),
        "no Ben or Cleo: {annas:?}"
    );
    assert_eq!(tags(&mut ben), [Some("Cleo".to_string())], "only Cleo");
    assert_eq!(tags(&mut cleo), [Some("Ben".to_string())], "only Ben");
    let realms: Vec<Realm> = (server.world_mut())
        .query::<(&TrafficCar, Option<&Realm>)>()
        .iter(server.world())
        .map(|(_, realm)| Realm::of(realm))
        .collect();
    assert!(realms.iter().all(|&realm| realm == Realm::NORMAL));
    // With traffic in the realm, it gets its own.
    (server.world_mut().resource_mut::<Traffic>().realms).insert(hunt, 5);
    run(&mut [&mut server, &mut anna, &mut ben, &mut cleo], 60);
    let in_hunt = (server.world_mut())
        .query::<(&TrafficCar, Option<&Realm>)>()
        .iter(server.world())
        .filter(|(_, realm)| Realm::of(*realm) == hunt)
        .count();
    assert_eq!(in_hunt, 5);
    assert_eq!(tags(&mut ben).len(), 6, "Cleo and the hunt's traffic");
    assert_eq!(tags(&mut anna).len(), annas.len(), "none of it for Anna");
    // The chat stays in its realm.
    (ben.world_mut().resource_mut::<Connection>()).write("Hi Cleo");
    (anna.world_mut().resource_mut::<Connection>()).write("Anyone?");
    run(&mut [&mut server, &mut anna, &mut ben, &mut cleo], 5);
    let said = |app: &App| -> Vec<String> {
        (chat(app).into_iter())
            .filter(|line| !line.starts_with('·'))
            .collect()
    };
    assert_eq!(said(&cleo), ["Ben: Hi Cleo"]);
    assert_eq!(said(&anna), ["Anna: Anyone?"]);
}

#[test]
fn a_joining_player_is_told_the_servers_time_of_day() {
    use crate::net::daytime::{Daytime, GameClock};
    let listener = LoopbackListener::default();
    let mut server = app();
    // A day in an hour, from six in the evening.
    server.add_plugins(ServerPlugin).insert_resource(
        Server::new(listener.clone())
            .with_clock(GameClock::new(60.0, 18.0))
            .with_weather_seed(5)
            .with_weather(crate::weather::Source::Fixed(crate::weather::Kind::Rain)),
    );
    let mut anna = player(&listener, "Anna", 0.0);
    // How far apart the player's clock and the server's are (game s).
    let apart = |server: &App, anna: &App| {
        let real = anna.world().resource::<Time<Real>>().elapsed_secs_f64();
        let ours = connection(anna).daytime.expect("told the time").at(real);
        let theirs = server.world().resource::<Daytime>().seconds;
        let d = (ours - theirs).abs();
        d.min(crate::net::daytime::DAY - d)
    };
    run(&mut [&mut server, &mut anna], 10);
    let daytime = *server.world().resource::<Daytime>();
    assert_eq!(daytime.clock.rate, 24.0);
    assert!((daytime.hour() - 18.0).abs() < 0.01, "{}", daytime.hour());
    // In step but for the frames the message took (24 game s a real second).
    assert!(apart(&server, &anna) < 10.0, "{}", apart(&server, &anna));
    // The player's runs on by itself (the server tells it again only every
    // `TELL_EVERY`).
    run(&mut [&mut server, &mut anna], 120);
    assert!(apart(&server, &anna) < 10.0, "{}", apart(&server, &anna));
    let later = server.world().resource::<Daytime>().seconds - daytime.seconds;
    assert!((later - 2.0 * 24.0).abs() < 1.0, "{later}");
    // The weather: the server's timeline, on the same game time (days on, unwrapped).
    let weather = connection(&anna).weather.expect("told the weather");
    assert_eq!(
        weather.timeline,
        crate::weather::Timeline {
            seed: 5,
            source: crate::weather::Source::Fixed(crate::weather::Kind::Rain),
        }
    );
    let real = anna.world().resource::<Time<Real>>().elapsed_secs_f64();
    let game = weather.game_seconds(real);
    let d = (game - server.world().resource::<Daytime>().seconds).abs();
    assert!(d < 10.0, "{game} {d}");
    assert_eq!(weather.now(real).kind(), crate::weather::Kind::Rain);
    // The trains: where the server has them at a time of its clock, the player has them
    // too (the clock on the server's timeline), and it knows what they look like.
    let anna_has = connection(&anna);
    assert_eq!(anna_has.train, Some(crate::rail::TrainLooks::built_in()));
    let ours = anna_has.server_clock.expect("told the time");
    // (The server's ground is flat here: Gerach's line.)
    let terrain = &crate::terrain::Terrain::baked();
    let railway = crate::rail::Railway::new(terrain);
    let mut moved = 0.0f32;
    for time in [5.0, 100.0, 1000.0, 2345.6, 4000.0] {
        let theirs = railway.trains(terrain, &daytime.clock, time);
        let mine = railway.trains(terrain, &ours, time);
        assert_eq!(theirs.len(), 1);
        let apart = theirs[0].body.position.distance(mine[0].body.position);
        assert!(apart < 1e-3, "{time}: {apart} m apart");
        moved = moved.max(
            theirs[0]
                .body
                .position
                .distance(railway.trains(terrain, &ours, 5.0)[0].body.position),
        );
    }
    assert!(moved > 100.0, "{moved}");
}
