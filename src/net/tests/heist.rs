//! Heists: the police, the getaway, busted.

use super::*;

/// A bank at the origin, its escape points along x.
fn bank_event() -> crate::events::Event {
    crate::events::parse("heist 0 0 Bank\nescape 150 0\nescape 300 0\nescape 600 0")
        .unwrap()
        .remove(0)
}

/// A player's game with the events' lobby and the bank at the origin.
fn robber(listener: &LoopbackListener, name: &str, x: f32) -> App {
    at_the_bank(player(listener, name, x))
}

/// `app` with the events' lobby and the bank at the origin.
fn at_the_bank(mut app: App) -> App {
    use crate::car::Held;
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    app.add_plugins(LobbyPlugin)
        .init_resource::<Held>()
        .insert_resource(choosing())
        .insert_resource(Events {
            list: vec![Placed {
                event: bank_event(),
                marker: Vec2::ZERO,
            }],
        });
    app
}

/// A heist: stopped on the bank's marker, a private lobby (another player there gets
/// one of their own); the loot picked, the start; in a realm of its own, no R; driven
/// to the escape point the heat picks and stopped there, it's over and the loot paid.
/// Giving up pays nothing.
#[test]
fn a_heist_runs_in_a_realm_of_its_own_and_pays_the_loot() {
    use crate::car::ResetRule;
    use crate::events::heist::{Ending, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::trade::START_MONEY;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(vec![bank_event()]);
    let mut anna = robber(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 6.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 90);
    // Anna stopped on the marker: her own lobby; Ben asking there gets his own.
    let lobby = round(all[1]).expect("Anna is at the bank");
    assert_eq!(lobby.game, Game::Heist(Settings::default()));
    act(all[2], Action::Enter(0));
    run(&mut all, 5);
    assert_eq!(
        round(all[1]).unwrap().players.len(),
        1,
        "a heist is private"
    );
    assert_eq!(round(all[2]).unwrap().players.len(), 1);
    let tags = |app: &mut App| -> Vec<Option<String>> {
        remote(app).into_iter().map(|(.., tag)| tag).collect()
    };
    assert_eq!(tags(all[2]), [Some("Anna".to_string())]);
    assert_eq!(connection(all[1]).owned.money, START_MONEY);
    // Too much is taken as the most there is; then the least, and off.
    act(
        all[1],
        Action::Game(Game::Heist(Settings {
            loot: 1,
            ..Settings::default()
        })),
    );
    act(all[1], Action::Start);
    run(&mut all, 30);
    let running = round(all[1]).unwrap();
    assert!(running.running());
    assert_eq!(running.heist().map(|s| s.loot), Some(2_000));
    assert_eq!(rule(all[0], all[1]), ResetRule::Never);
    // The police are sent to her realm, after her.
    let police = |server: &mut App| -> (Vec<usize>, usize) {
        let wanted = (server.world_mut())
            .query_filtered::<(), With<crate::traffic::Wanted>>()
            .iter(server.world())
            .count();
        let traffic = server.world().resource::<crate::traffic::Traffic>();
        (
            traffic.police.values().map(|force| force.cars).collect(),
            wanted,
        )
    };
    assert_eq!(police(all[0]), (vec![2], 1));
    assert_eq!(tags(all[2]), [], "Anna is in a world of her own");
    assert_eq!(tags(all[1]), []);
    // Heat 1: one of the two nearest escape points.
    let escape = running.escape(&connection(all[1]).events).unwrap();
    assert!([150.0, 300.0].contains(&escape.x), "{escape}");
    // Driven there and stopped on it: without a garage park, paid at once.
    drive_to(&mut all, 1, escape);
    run(&mut all, 20);
    let after = round(all[1]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Heist(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(outcome.robber, "Anna");
    assert_eq!(outcome.loot, 2_000);
    assert!(matches!(outcome.ending, Ending::Escaped(_)), "{outcome:?}");
    assert_eq!(connection(all[1]).owned.money, START_MONEY + 200_000);
    assert_eq!(police(all[0]), (vec![], 0), "no police once it's over");
    // Everyone hears of it, in whatever world they are.
    let heard = |app: &mut App, text: &str| {
        (connection(app).chat.iter()).any(|line| line.from.is_none() && line.text == text)
    };
    let news = format!("Anna got away with {}", crate::trade::euros(200_000));
    assert!(heard(all[2], &news), "{:?}", connection(all[2]).chat);
    assert!(heard(all[1], &news));
    // Robbed lately: not again until the cooldown's over (the window says how long).
    let ready = round(all[1]).unwrap().heist().unwrap().ready;
    let now = all[0].world().resource::<Time<Real>>().elapsed_secs_f64();
    assert!(
        f64::from(ready) > now + crate::events::heist::COOLDOWN - 120.0,
        "{ready}"
    );
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(!round(all[1]).unwrap().running(), "robbed again at once");
    // Ben robs his and gives up: nothing.
    act(all[2], Action::Start);
    run(&mut all, 10);
    assert!(round(all[2]).unwrap().running());
    act(all[2], Action::Leave);
    run(&mut all, 10);
    assert_eq!(round(all[2]), None);
    assert_eq!(connection(all[2]).owned.money, START_MONEY);
    assert!(heard(all[1], "Ben gave up a heist"));
}

/// A hot heist (heat 5) gets the police helicopter over the robber once the police
/// come (`Level::join` after the start); a cool one (heat 1) none.
#[test]
fn a_hot_heist_has_the_police_helicopter_over_the_robber() {
    use crate::events::heist::{Settings, level};
    use crate::events::round::{Action, Game};
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(vec![bank_event()]);
    let mut anna = robber(&listener, "Anna", 0.0);
    let mut ben = robber(&listener, "Ben", 0.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 90);
    act(
        all[1],
        Action::Game(Game::Heist(Settings {
            loot: 250_000,
            ..Settings::default()
        })),
    );
    act(all[1], Action::Start);
    act(
        all[2],
        Action::Game(Game::Heist(Settings {
            loot: 2_000,
            ..Settings::default()
        })),
    );
    act(all[2], Action::Start);
    run(&mut all, 30);
    assert!(connection(all[1]).police_heli.is_none(), "too soon");
    run(&mut all, (f64::from(level(5).join) / FRAME) as usize);
    let (pose, _) = connection(all[1])
        .police_heli
        .expect("no police helicopter");
    let at = car(all[1]).body.position;
    assert!(pose.position.xz().distance(at.xz()) < 20.0, "{pose:?}");
    assert!(pose.position.y > at.y + 30.0);
    assert!(connection(all[2]).police_heli.is_none(), "heat 1 has none");
}

/// Drives player `i`'s car (by hand) to `to` at 20 m/s, their round running all the
/// way, and stops it there.
fn drive_to(all: &mut [&mut App], i: usize, to: Vec2) {
    let from = car(all[i]).body.position.xz();
    let way = to - from;
    let mut s = 0.0;
    while s < way.length() {
        s = (s + 8.0).min(way.length());
        let p = from + way.normalize() * s;
        teleport(all[i], |car| {
            car.body.position = Vec3::new(p.x, car.body.position.y, p.y);
            car.body.velocity = Vec3::new(way.x, 0.0, way.y).normalize() * 20.0;
        });
        run(all, 3);
        assert!(
            round(all[i]).unwrap().running(),
            "not there yet at {s:.0} m"
        );
    }
    teleport(all[i], |car| car.body.velocity = Vec3::ZERO);
}

/// A heist's getaway: the escort waits over the escape point (seen by the robber);
/// stopped there, it comes down for the car, and the server has it (no giving up
/// then); it carries it to the garage park, sets it down there and the loot is paid;
/// the robber is out of the round where the escort put them (not back at the bank),
/// told to go into the garage park.
#[test]
fn a_heist_gets_away_by_helicopter_to_the_garage_park() {
    use crate::car::Spectating;
    use crate::events::round::{Action, Game};
    use crate::trade::START_MONEY;
    let taken = |server: &mut App, name: &str| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        (peers.iter(server.world()))
            .any(|peer| peer.name.as_deref() == Some(name) && peer.shadow.taken())
    };
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let garage = crate::shops::Shop {
        kind: crate::shops::ShopKind::Garage,
        name: "Garages".to_string(),
        at: Vec2::new(225.0, 60.0),
        sells: Vec::new(),
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![garage.clone()]));
    (server.world_mut().resource_mut::<Server>()).set_events(vec![bank_event()]);
    // (Driving: the server drives her car, and so the escort's flight, from her
    // inputs.)
    let mut anna = at_the_bank(driver(&listener, "Anna"));
    let mut all = [&mut server, &mut anna];
    run(&mut all, 90);
    act(all[1], Action::Game(Game::Heist(Default::default())));
    act(all[1], Action::Start);
    run(&mut all, 30);
    let running = round(all[1]).unwrap();
    let escape = running.escape(&connection(all[1]).events).unwrap();
    // The escort waits over the escape point.
    let (pose, _) = connection(all[1]).hunt_heli.expect("no escort");
    assert!(pose.position.xz().distance(escape) < 20.0, "{pose:?}");
    assert!(pose.position.y > 30.0);
    drive_to(&mut all, 1, escape);
    run(&mut all, 30);
    let carried = round(all[1]).unwrap();
    assert!(carried.escorted(), "{:?}", carried.phase);
    assert!(taken(all[0], "Anna"), "the server hasn't got the car");
    let notice = all[1]
        .world()
        .resource::<Spectating>()
        .notice()
        .map(str::to_string);
    assert!(notice.is_some_and(|n| n.contains("Got away")));
    // No giving up now.
    act(all[1], Action::Leave);
    run(&mut all, 5);
    assert!(round(all[1]).is_some_and(|round| round.escorted()));
    assert_eq!(connection(all[1]).owned.money, START_MONEY, "paid too soon");
    // Carried to the garage park (on flat land without roads, its building's point).
    let mut highest = f32::NEG_INFINITY;
    for _ in 0..60 * 40 {
        run(&mut all, 1);
        let at = on_server(all[0], "Anna").unwrap_or(Vec3::NEG_INFINITY);
        highest = highest.max(at.y);
        if round(all[1]).is_none() {
            break;
        }
    }
    assert_eq!(round(all[1]), None, "never set down");
    assert!(highest > 5.0, "only lifted to {highest}");
    run(&mut all, 30);
    let there = on_server(all[0], "Anna").unwrap();
    assert!(there.xz().distance(garage.at) < 1.0, "set down at {there}");
    assert!(car(all[1]).body.position.distance(there) < 0.5);
    assert_eq!(connection(all[1]).owned.money, START_MONEY + 1_000_000);
    let (shop, said, _) = connection(all[1]).into_shop.clone().expect("not told");
    assert_eq!(shop, 0);
    assert!(said.contains("got away with 10 000"), "{said}");
}

/// The peer called `name` on `server`, to look at or change.
#[cfg(not(target_arch = "wasm32"))]
fn peer_mut<'a>(server: &'a mut App, name: &str) -> Mut<'a, crate::net::server::Peer> {
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    (peers.iter_mut(server.world_mut()))
        .find(|peer| peer.name.as_deref() == Some(name))
        .unwrap()
}

/// Whether a player's game has a car.
#[cfg(not(target_arch = "wasm32"))]
fn has_car(app: &mut App) -> bool {
    (app.world_mut().query_filtered::<(), With<Car>>())
        .iter(app.world())
        .count()
        > 0
}

/// A heist's robber busted: stopped with a police car by her for `BUST_TIME`, the
/// police impound her car (with her account, in the database: she's without one when
/// she comes back) and she's put in the garage park's hall without one, kept there (her
/// game says it's still there) until she drives one of the garage's out. Giving up a
/// heist under way is a bust too.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_busted_robber_loses_the_car_and_drives_out_of_the_garage() {
    use crate::events::heist::BUST_TIME;
    use crate::events::round::{Action, Game};
    use crate::owned::{Parked, Stash};
    use crate::traffic::{Realm, TrafficCar};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, false);
    let garage = crate::shops::Shop {
        kind: crate::shops::ShopKind::Garage,
        name: "Garages".to_string(),
        at: Vec2::new(225.0, 60.0),
        sells: Vec::new(),
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![garage.clone()]));
    (server.world_mut().resource_mut::<Server>()).set_events(vec![bank_event()]);
    let mut anna = at_the_bank(account_driver(&listener, "Anna", "secret"));
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    // A second car in her garage: a copy of hers.
    {
        let mut peer = peer_mut(&mut server, "Anna");
        let (spec, car) = peer.shadow.kept().unwrap();
        let parked = Parked {
            spec: spec.clone(),
            condition: crate::saved::Condition::of(car),
        };
        peer.owned.cars.push(parked);
        peer.owned.touch();
    }
    let mut all = [&mut server, &mut anna];
    run(&mut all, 90);
    act(all[1], Action::Game(Game::Heist(Default::default())));
    act(all[1], Action::Start);
    run(&mut all, 30);
    assert!(round(all[1]).unwrap().running());
    // A police car stops by her, in her realm.
    let (realm, at) = {
        let mut peers = all[0]
            .world_mut()
            .query::<(&crate::net::server::Peer, &Realm)>();
        let (peer, realm) = (peers.iter(all[0].world()))
            .find(|(peer, _)| peer.name.as_deref() == Some("Anna"))
            .expect("Anna has no realm");
        (*realm, peer.shadow.car().unwrap().body.position.xz())
    };
    let catalogue = all[0]
        .world()
        .resource::<crate::catalogue::Current>()
        .0
        .clone();
    let police = TrafficCar::police_standing(&catalogue, 9_999, at + Vec2::new(0.0, 8.0));
    all[0].world_mut().spawn((police, realm));
    run(&mut all, 30);
    assert!(round(all[1]).unwrap().cornered().is_some(), "not cornered");
    run(&mut all, (BUST_TIME / FRAME) as usize + 30);
    // Busted: no round, no car, in the garage park's hall.
    assert_eq!(round(all[1]), None);
    assert_eq!(connection(all[1]).carless, Some(0));
    assert!(!has_car(all[1]), "her game still has the car");
    let (shop, said, _) = connection(all[1]).into_shop.clone().unwrap();
    assert_eq!(shop, 0);
    assert!(said.contains("was busted"), "{said}");
    assert_eq!(connection(all[1]).owned.impounded, 1);
    {
        let peer = peer_mut(all[0], "Anna");
        assert!(peer.carless());
        assert_eq!(peer.owned.impounded.len(), 1);
        assert_eq!(peer.owned.cars.len(), 1);
    }
    assert_eq!(on_server(all[0], "Anna"), None);
    // Without a car for longer than a silent player is kept: still there.
    run(&mut all, (35.0 / FRAME) as usize);
    assert!(matches!(connection(all[1]).status, Status::Joined { .. }));
    // Gone and back: still without a car, in the hall (kept in the database).
    all[1].world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server], 5);
    let mut back = at_the_bank(account_driver(&listener, "Anna", "secret"));
    assert!(matches!(
        log_in(&mut server, &mut back),
        Status::Joined { .. }
    ));
    assert_eq!(connection(&back).carless, Some(0));
    assert!(!has_car(&mut back));
    assert_eq!(connection(&back).owned.impounded, 1);
    // No free car with one in the garage.
    back.world_mut()
        .resource_mut::<Connection>()
        .say(&protocol::ToServer::Stash(Stash::FreeCar));
    run(&mut [&mut server, &mut back], 30);
    let (why, _) = connection(&back).refused.clone().expect("not refused");
    assert!(why.contains("in your garage"), "{why}");
    assert_eq!(connection(&back).carless, Some(0));
    assert!(!has_car(&mut back));
    // Out in the garage's car, at the garage park.
    back.world_mut()
        .resource_mut::<Connection>()
        .say(&protocol::ToServer::Stash(Stash::Drive { car: 0 }));
    run(&mut [&mut server, &mut back], 120);
    assert_eq!(connection(&back).carless, None);
    assert!(has_car(&mut back));
    assert!(car(&mut back).body.position.xz().distance(garage.at) < 1.0);
    let there = on_server(&mut server, "Anna").expect("no car on the server");
    assert!(there.xz().distance(garage.at) < 1.0, "{there}");
    assert!(connection(&back).owned.cars.is_empty());
    assert!(!peer_mut(&mut server, "Anna").carless());

    // Ben robs his and gives up: busted, his car impounded, and his garage is empty.
    let mut ben = at_the_bank(account_driver(&listener, "Ben", "secret"));
    assert!(matches!(
        log_in(&mut server, &mut ben),
        Status::Joined { .. }
    ));
    let mut all = [&mut server, &mut ben];
    run(&mut all, 20);
    act(all[1], Action::Game(Game::Heist(Default::default())));
    act(all[1], Action::Start);
    run(&mut all, 30);
    assert!(round(all[1]).unwrap().running());
    act(all[1], Action::Leave);
    run(&mut all, 30);
    assert_eq!(connection(all[1]).carless, Some(0));
    assert!(!has_car(all[1]));
    let (_, said, _) = connection(all[1]).into_shop.clone().unwrap();
    assert!(said.contains("gave up"), "{said}");
    {
        let peer = peer_mut(all[0], "Ben");
        assert_eq!(peer.owned.impounded.len(), 1);
        assert!(peer.owned.cars.is_empty());
    }
    // Nothing left: his parents give him the start car, once, at the garage park.
    let free = protocol::ToServer::Stash(Stash::FreeCar);
    all[1].world_mut().resource_mut::<Connection>().say(&free);
    run(&mut all, 120);
    assert_eq!(connection(all[1]).carless, None);
    assert!(has_car(all[1]));
    let start = all[0].world().resource::<crate::catalogue::Current>().start;
    assert_eq!(car(all[1]).setup.build.chassis, start);
    assert!(car(all[1]).body.position.xz().distance(garage.at) < 1.0);
    let there = on_server(all[0], "Ben").expect("no car on the server");
    assert!(there.xz().distance(garage.at) < 1.0, "{there}");
    all[1].world_mut().resource_mut::<Connection>().say(&free);
    run(&mut all, 30);
    let (why, _) = connection(all[1]).refused.clone().expect("not refused");
    assert!(why.contains("You have a car"), "{why}");
    assert!(
        peer_mut(all[0], "Ben").owned.cars.is_empty(),
        "a second car"
    );
    let _ = std::fs::remove_file(file);
}
