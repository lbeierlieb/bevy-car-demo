//! ECU logs: recorded by the server, saved, fetched and deleted.

use super::*;

fn ask_log(player: &mut App, ask: crate::logs::LogAsk) {
    let message = protocol::ToServer::Log(ask);
    player
        .world_mut()
        .resource_mut::<Connection>()
        .say(&message);
}

/// A log is recorded on the server from its own copy of the car: not with a stock
/// ECU; with a programmable one it runs until stopped and waits to be saved; another
/// ECU fitted (a change of car) stops it.
#[test]
fn the_server_records_a_log_of_a_programmable_ecu() {
    use crate::logs::LogAsk;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // (Parts for hardware the factory doesn't fit.)
    every_variant(&mut server);
    let shop = crate::shops::Shop {
        kind: crate::shops::ShopKind::named("car"),
        name: "Workshop".to_string(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: vec!["ecu.*".into()],
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    ask_log(&mut anna, LogAsk::Start { tune: None });
    run(&mut [&mut server, &mut anna], 10);
    let logging = &connection(&anna).logging;
    assert_eq!(logging.said.as_deref(), Some("A programmable ECU logs"));
    assert_eq!(logging.recording, None);

    fit_ecu(&mut server, &mut anna, "ecu.programmable-4");
    let tune = Some("Track".to_string());
    ask_log(&mut anna, LogAsk::Start { tune: tune.clone() });
    run(&mut [&mut server, &mut anna], 120);
    let logging = &connection(&anna).logging;
    assert_eq!((logging.recording, &logging.said), (Some(0.05), &None));
    let samples = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let peer = peers.single(server.world()).unwrap();
        peer.logging.recorder().map(|recorder| recorder.log.len())
    };
    // Two seconds at 20 a second (give or take one, by where the steps fell).
    let recorded = samples(&mut server).unwrap();
    assert!((40..=42).contains(&recorded), "{recorded} samples");
    ask_log(&mut anna, LogAsk::Stop);
    run(&mut [&mut server, &mut anna], 10);
    let logging = &connection(&anna).logging;
    assert_eq!(logging.recording, None);
    let unsaved = logging.unsaved.clone().unwrap();
    assert!((2.0..2.4).contains(&unsaved.seconds), "{}", unsaved.seconds);
    assert_eq!(unsaved.tune, tune);
    assert_eq!(
        unsaved.ecu,
        car(&mut anna).setup.engine.parts.ecu_def().name
    );
    assert!(unsaved.size > 1000);

    // A change of car stops it.
    ask_log(&mut anna, LogAsk::Start { tune: None });
    run(&mut [&mut server, &mut anna], 30);
    assert!(connection(&anna).logging.recording.is_some());
    assert_eq!(connection(&anna).logging.unsaved, None, "the last one gone");
    fit_ecu(&mut server, &mut anna, "ecu.programmable-10");
    let logging = &connection(&anna).logging;
    assert_eq!(logging.recording, None);
    assert_eq!(
        logging.said.as_deref(),
        Some("The car changed: the log stopped")
    );
    assert!(logging.unsaved.is_some());
}

/// The test server with a workshop selling ECUs where players start.
fn with_ecu_shop(server: &mut App) {
    let shop = crate::shops::Shop {
        kind: crate::shops::ShopKind::named("car"),
        name: "Workshop".to_string(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: vec!["ecu.*".into()],
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
}

/// Runs until `done` (the database may take its time).
fn run_until(apps: &mut [&mut App], mut done: impl FnMut(&mut App) -> bool) {
    let started = std::time::Instant::now();
    loop {
        run(apps, 1);
        if done(apps[apps.len() - 1]) {
            return;
        }
        assert!(started.elapsed() < DATABASE_WAIT, "never done");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A log of `samples` samples of every channel `player`'s car has, rpm counting up.
fn made_log(player: &mut App, samples: usize) -> crate::logs::Log {
    use crate::logs::{Channel, Log, channels_of};
    let mut log = Log::new(channels_of(&car(player)));
    for i in 0..samples {
        let rpm = 1000.0 + i as f32;
        log.push(log.channels.clone().iter().map(|&c| match c {
            Channel::Rpm => rpm,
            _ => 1.0,
        }));
    }
    log
}

/// The player's saved log `id`, fetched in pieces.
fn fetch_log(server: &mut App, player: &mut App, id: i64) -> crate::logs::Log {
    crate::logs::fetch::open(&mut player.world_mut().resource_mut::<Connection>(), id);
    run_until(&mut [server, player], |p| {
        connection(p).log_fetched.is_some()
    });
    let (got, log) = player
        .world_mut()
        .resource_mut::<Connection>()
        .log_fetched
        .take()
        .unwrap();
    assert_eq!(got, id);
    log.unwrap()
}

/// A guest saves logs for the session: recorded on the server or a dyno run's sent up,
/// with a note, fetched in pieces, no more than `MOST_LOGS`, deleted.
#[test]
fn a_guest_saves_logs_fetches_and_deletes_them() {
    use crate::logs::{LogAsk, MOST_LOGS};
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // (Parts for hardware the factory doesn't fit.)
    every_variant(&mut server);
    with_ecu_shop(&mut server);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    fit_ecu(&mut server, &mut anna, "ecu.programmable-4");
    ask_log(&mut anna, LogAsk::Start { tune: None });
    run(&mut [&mut server, &mut anna], 60);
    ask_log(&mut anna, LogAsk::Stop);
    ask_log(
        &mut anna,
        LogAsk::Save {
            note: " first\nlap ".into(),
        },
    );
    run(&mut [&mut server, &mut anna], 10);
    let logging = connection(&anna).logging.clone();
    assert_eq!(logging.said.as_deref(), Some("Log saved"));
    assert_eq!(logging.unsaved, None);
    let first = logging.saved[0].clone();
    assert_eq!((first.note.as_str(), first.dyno), ("first lap", false));
    let log = fetch_log(&mut server, &mut anna, first.id);
    assert_eq!(log.seconds(), first.seconds);

    // A dyno run's log, sent up in pieces (big enough for several).
    let big = made_log(&mut anna, 4000);
    assert!(big.to_bytes().len() > 2 * crate::logs::PIECE);
    crate::logs::view::upload(&mut anna.world_mut().resource_mut::<Connection>(), &big);
    run(&mut [&mut server, &mut anna], 10);
    let unsaved = connection(&anna).logging.unsaved.clone().unwrap();
    assert!(unsaved.dyno);
    assert_eq!(unsaved.seconds, 200.0);
    ask_log(
        &mut anna,
        LogAsk::Save {
            note: String::new(),
        },
    );
    run(&mut [&mut server, &mut anna], 10);
    let second = connection(&anna).logging.saved[1].clone();
    assert_eq!(fetch_log(&mut server, &mut anna, second.id), big);

    // Up to the most there may be; then saving waits for one deleted.
    let small = made_log(&mut anna, 10);
    for _ in 2..MOST_LOGS {
        crate::logs::view::upload(&mut anna.world_mut().resource_mut::<Connection>(), &small);
        ask_log(
            &mut anna,
            LogAsk::Save {
                note: String::new(),
            },
        );
    }
    run(&mut [&mut server, &mut anna], 10);
    assert_eq!(connection(&anna).logging.saved.len(), MOST_LOGS);
    crate::logs::view::upload(&mut anna.world_mut().resource_mut::<Connection>(), &small);
    ask_log(
        &mut anna,
        LogAsk::Save {
            note: String::new(),
        },
    );
    run(&mut [&mut server, &mut anna], 10);
    let logging = connection(&anna).logging.clone();
    assert_eq!(logging.saved.len(), MOST_LOGS);
    assert!(logging.said.unwrap().contains("delete one"));
    assert!(logging.unsaved.is_some(), "kept to save");
    ask_log(&mut anna, LogAsk::Delete { id: first.id });
    ask_log(
        &mut anna,
        LogAsk::Save {
            note: "last".into(),
        },
    );
    run(&mut [&mut server, &mut anna], 10);
    let logging = connection(&anna).logging.clone();
    assert_eq!(logging.saved.len(), MOST_LOGS);
    assert!(logging.saved.iter().all(|log| log.id != first.id));
    assert_eq!(logging.saved.last().unwrap().note, "last");
    // A deleted one is gone.
    crate::logs::fetch::open(&mut anna.world_mut().resource_mut::<Connection>(), first.id);
    run(&mut [&mut server, &mut anna], 10);
    let fetched = connection(&anna).log_fetched.clone().unwrap();
    assert_eq!(fetched, (first.id, Err("That log is gone".to_string())));
}

/// An account's logs are kept in the database: there when they come back, the samples
/// read from it when fetched.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_accounts_logs_are_kept_between_sessions() {
    use crate::logs::LogAsk;
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, false);
    // (Parts for hardware the factory doesn't fit.)
    every_variant(&mut server);
    with_ecu_shop(&mut server);
    let mut anna = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    fit_ecu(&mut server, &mut anna, "ecu.programmable-4");
    let big = made_log(&mut anna, 3000);
    crate::logs::view::upload(&mut anna.world_mut().resource_mut::<Connection>(), &big);
    ask_log(
        &mut anna,
        LogAsk::Save {
            note: "Kept".into(),
        },
    );
    run_until(&mut [&mut server, &mut anna], |anna| {
        connection(anna).logging.saved.len() == 1
    });
    anna.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server], 5);

    let mut back = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut back),
        Status::Joined { .. }
    ));
    let saved = connection(&back).logging.saved.clone();
    assert_eq!(saved.len(), 1);
    assert_eq!((saved[0].note.as_str(), saved[0].dyno), ("Kept", true));
    assert_eq!(fetch_log(&mut server, &mut back, saved[0].id), big);
    ask_log(&mut back, LogAsk::Delete { id: saved[0].id });
    run_until(&mut [&mut server, &mut back], |back| {
        connection(back).logging.saved.is_empty()
    });
    let _ = std::fs::remove_file(file);
}
