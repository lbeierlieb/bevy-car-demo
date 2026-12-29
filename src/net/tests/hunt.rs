//! The car hunt.

use super::*;

/// A car hunt: into the lobby on the marker, the hunted's part handed over, the
/// settings, the start; the round in a realm of its own; the hunted caught standing
/// still; everyone back in the lobby, told how it ended.
#[test]
fn a_car_hunt_runs_in_a_realm_of_its_own() {
    use crate::events::hunt::{Ending, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::events::view::Act;
    let listener = LoopbackListener::default();
    let events = crate::events::parse("hunt 0 0 0 Hunt").unwrap();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(events);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 6.0);
    let mut cleo = player(&listener, "Cleo", 40.0);
    let mut all = [&mut server, &mut anna, &mut ben, &mut cleo];
    run(&mut all, 20);
    let id = |app: &App| match connection(app).status {
        Status::Joined { you } => you,
        _ => panic!("not joined"),
    };
    let (anna_id, ben_id) = (id(all[1]), id(all[2]));
    // Too far from the marker: nothing.
    act(all[3], Action::Enter(0));
    act(all[1], Action::Enter(0));
    run(&mut all, 5);
    act(all[2], Action::Enter(0));
    run(&mut all, 5);
    assert_eq!(round(all[3]), None, "Cleo is too far away");
    let lobby = round(all[2]).expect("Ben is in the lobby");
    assert_eq!(lobby.players, [anna_id, ben_id]);
    assert_eq!(lobby.host, anna_id, "the first in is hunted");
    assert_eq!(connection(all[3]).busy.len(), 2, "Cleo sees who's in it");
    // Only the hunted sets things and starts (the lobby's menu says so too).
    assert!(row(all[2], "Start the hunt").is_none());
    assert!(!row(all[2], "Traffic").unwrap().enabled);
    act(all[2], Action::Start);
    run(&mut all, 5);
    press(all[1], "Ben: make them the hunted");
    let settings = Settings {
        head_start: 2,
        traffic: false,
        ..Settings::default()
    };
    run(&mut all, 5);
    act(all[1], Action::Game(Game::Hunt(settings.clone())));
    run(&mut all, 5);
    let lobby = round(all[1]).unwrap();
    assert_eq!(lobby.host, ben_id);
    assert!(!lobby.running());
    assert_eq!(
        lobby.game,
        Game::Hunt(Settings::default()),
        "Anna isn't hunted any more"
    );
    // Ben's settings through the lobby's rows.
    menu_act(all[2], "Head start", Act::Slide(2.0));
    menu_act(all[2], "Traffic", Act::Toggle(false));
    run(&mut all, 5);
    assert_eq!(round(all[2]).unwrap().game, Game::Hunt(settings.clone()));
    press(all[2], "Start the hunt");
    run(&mut all, 30);
    let running = round(all[1]).unwrap();
    assert!(running.running());
    assert_eq!(running.game, Game::Hunt(settings));
    // In a realm of their own: Cleo, 40 m away, sees neither; they see each other
    // (named, and on each other's map).
    let tags = |app: &mut App| -> Vec<Option<String>> {
        remote(app).into_iter().map(|(.., tag)| tag).collect()
    };
    assert_eq!(tags(all[3]), []);
    assert_eq!(tags(all[1]), [Some("Ben".to_string())]);
    // (Cleo, from before, fades from the map after 3 s.)
    run(&mut all, 60 * 4);
    let now = all[1].world().resource::<Time<Real>>().elapsed_secs_f64();
    assert_eq!(connection(all[1]).on_map(now).count(), 1);
    // A helicopter holds over the hunted, sent to everyone in the round alone.
    let ben_at = all[2]
        .world_mut()
        .query::<&Car>()
        .single(all[2].world())
        .unwrap();
    let ben_at = ben_at.body.position;
    for i in [1, 2] {
        let (heli, heard) = connection(all[i]).hunt_heli.expect("no helicopter");
        assert!(now - heard < 0.2, "not sent lately");
        let above = heli.position - ben_at;
        assert!(above.xz().length() < 10.0, "{above}");
        assert!((above.y - crate::heli::CHASE_HEIGHT).abs() < 5.0, "{above}");
    }
    assert!(connection(all[3]).hunt_heli.is_none());
    // Ben stands still: caught 10 s after the head start.
    run(&mut all, 60 * 5);
    assert!(round(all[2]).unwrap().running(), "not yet");
    run(&mut all, 60 * 4);
    let after = round(all[2]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Hunt(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(outcome.hunted, "Ben");
    let Ending::Caught(time) = outcome.ending else {
        panic!("{outcome:?}");
    };
    assert!((9.5..11.0).contains(&time), "{time}");
    assert_eq!(after.players, [anna_id, ben_id], "both in the lobby");
    run(&mut all, 60);
    assert_eq!(tags(all[3]).len(), 2, "back in Cleo's world");
    // The hunted leaving ends a round under way.
    act(all[2], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    act(all[2], Action::Leave);
    run(&mut all, 10);
    assert_eq!(round(all[2]), None);
    // Anna back by the marker (the server puts her there), in its lobby once stopped.
    run(&mut all, 90);
    let after = round(all[1]).unwrap();
    assert_eq!(after.players, [anna_id]);
    assert_eq!(after.host, anna_id);
    let Phase::Lobby {
        last: Some(Outcome::Hunt(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(outcome.ending, Ending::HuntedLeft);
    assert_eq!(connection(all[3]).busy.len(), 1);
}

/// A server with a car hunt at the origin.
fn hunt_server(listener: &LoopbackListener) -> App {
    let events = crate::events::parse("hunt 0 0 0 Hunt").unwrap();
    let mut server = server(listener);
    (server.world_mut().resource_mut::<Server>()).set_events(events);
    server
}

/// A player's game with the events' lobby, the car hunt at the origin on its map.
fn hunter(listener: &LoopbackListener, name: &str, x: f32) -> App {
    let mut app = player(listener, name, x);
    hunter_of(&mut app);
    app
}

/// Makes a player's game a hunter's (`hunter`).
fn hunter_of(app: &mut App) {
    use crate::car::Held;
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    let event = crate::events::parse("hunt 0 0 0 Hunt").unwrap().remove(0);
    app.add_plugins(LobbyPlugin)
        .init_resource::<Held>()
        .insert_resource(choosing())
        .insert_resource(Events {
            list: vec![Placed {
                event: event.listed(),
                marker: Vec2::ZERO,
            }],
        });
}

/// Tagging: a hunter's car touching the hunted's ends the round at once.
#[test]
fn a_hunter_tags_the_hunted() {
    use crate::events::hunt::{Catch, Ending, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    let listener = LoopbackListener::default();
    let mut server = hunt_server(&listener);
    let mut anna = hunter(&listener, "Anna", 0.0);
    let mut ben = hunter(&listener, "Ben", 3.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 90);
    let lobby = round(all[1]).expect("in the lobby by stopping on the marker");
    let you = |app: &App| match connection(app).status {
        Status::Joined { you } => you,
        _ => panic!("not joined"),
    };
    let (h, k) = if you(all[1]) == lobby.host {
        (1, 2)
    } else {
        (2, 1)
    };
    let settings = Settings {
        head_start: 0,
        traffic: false,
        catch: Catch::Tag,
        ..Settings::default()
    };
    act(all[h], Action::Game(Game::Hunt(settings)));
    act(all[h], Action::Start);
    run(&mut all, 10);
    assert!(round(all[k]).unwrap().running());
    // Apart first (they waited as ghosts, which the shops' plugin, not here, would stop
    // wanting), then the hunter's car into the hunted's.
    for i in [h, k] {
        all[i].world_mut().resource_mut::<WantsGhost>().0 = false;
    }
    teleport(all[k], move |car| car.body.position.x += 30.0);
    run(&mut all, 30);
    assert!(round(all[k]).unwrap().running(), "nobody touched yet");
    let at = car(all[h]).body.position;
    teleport(all[k], move |car| car.body.position = at + Vec3::X * 1.5);
    run(&mut all, 20);
    let after = round(all[h]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Hunt(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    let hunter_name = if k == 1 { "Anna" } else { "Ben" };
    let Ending::Tagged { by, after } = &outcome.ending else {
        panic!("{outcome:?}");
    };
    assert_eq!(by, hunter_name);
    assert!(*after < 2.0, "{after}");
}

/// The special rescue doesn't take a car out of a round (the hunted, whom R doesn't rescue
/// either, to a shop far away): refused, saying why. In the normal world it does.
#[test]
fn the_special_rescue_takes_no_car_out_of_a_round() {
    use crate::events::hunt::{Cars, Settings};
    use crate::events::round::{Action, Game};
    let listener = LoopbackListener::default();
    let mut server = hunt_server(&listener);
    let shop = crate::shops::Shop {
        kind: crate::shops::ShopKind::Gas,
        name: "Pump".into(),
        at: Vec2::new(400.0, 0.0),
        heading: 0.0,
        sells: Vec::new(),
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
    let mut anna = hunter(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 90);
    let mut ben = hunter(&listener, "Ben", 3.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 90);
    let settings = Settings {
        traffic: false,
        cars: Cars::Own,
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Hunt(settings)));
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    teleport(all[1], |car| car.refuel(0.0));
    run(&mut all, 5);
    let rescued = |all: &mut [&mut App]| {
        let ask = protocol::ToServer::Rescue { to: 0 };
        all[1].world_mut().resource_mut::<Connection>().say(&ask);
        run(all, 20);
        let mut peers = all[0].world_mut().query::<&crate::net::server::Peer>();
        let peer = peers.iter(all[0].world()).min_by_key(|peer| peer.id);
        let shadow = &peer.unwrap().shadow;
        assert!(shadow.latest().unwrap().stranded());
        shadow.taken()
    };
    assert!(!rescued(&mut all), "carried out of the round");
    let (why, _) = connection(all[1]).refused.clone().expect("a reason");
    assert!(why.contains("event"), "{why}");
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert!(rescued(&mut all));
}

/// A player's game in a car hunt: stopping on the marker goes in, the round lends
/// the trim it says (not the start car's) to everyone, holds the hunters for the head
/// start and sets what R does; at the end everyone has their own car back, as it was.
#[test]
fn a_hunt_lends_cars_and_gives_them_back() {
    use crate::car::{Held, ResetRule};
    use crate::events::hunt::{Cars, Settings};
    use crate::events::round::{Action, Game};
    let listener = LoopbackListener::default();
    let mut server = hunt_server(&listener);
    let mut anna = hunter(&listener, "Anna", 0.0);
    let mut ben = hunter(&listener, "Ben", 3.0);
    teleport(&mut anna, move |car| car.refuel(0.5));
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 30);
    let annas_fuel = car(all[1]).fuel.litres();
    let annas = crate::spec::CarSpec::of(&car(all[1]).setup);
    let catalogue = crate::catalogue::builtin();
    let merrow = crate::spec::CarSpec::of(&CarSetup::of_trim(&catalogue, "merrow.r80").unwrap());
    assert_ne!(annas, merrow);
    run(&mut all, 60);
    let lobby = round(all[1]).expect("in the lobby by stopping on the marker");
    assert_eq!(lobby.players.len(), 2);
    // Whoever came in first is hunted.
    let you = |app: &App| match connection(app).status {
        Status::Joined { you } => you,
        _ => panic!("not joined"),
    };
    let (h, k) = if you(all[1]) == lobby.host {
        (1, 2)
    } else {
        (2, 1)
    };
    let settings = Settings {
        head_start: 2,
        hunters_reset: false,
        cars: Cars::Trim(trim("merrow.r80")),
        traffic: false,
        ..Settings::default()
    };
    act(all[h], Action::Game(Game::Hunt(settings.clone())));
    run(&mut all, 5);
    assert_eq!(
        round(all[k]).unwrap().game,
        Game::Hunt(settings),
        "the hunter sees it"
    );
    act(all[h], Action::Start);
    run(&mut all, 10);
    // Both lent the roadster, on the server too.
    for i in [1, 2] {
        assert_eq!(crate::spec::CarSpec::of(&car(all[i]).setup), merrow, "lent");
    }
    let specs = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        (peers.iter(server.world()))
            .map(|peer| peer.shadow.spec().cloned())
            .collect::<Vec<_>>()
    };
    assert!(
        specs(all[0])
            .iter()
            .all(|spec| spec.as_ref() == Some(&merrow))
    );
    // Lent cars come full.
    let full = car(all[1]).setup.tank.litres;
    let fuel = |app: &mut App| car(app).fuel.litres();
    assert!((fuel(all[1]) - full).abs() < 0.01, "Anna's lent car");
    // The server lends the same.
    let on_server = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let mut litres: Vec<f32> = (peers.iter(server.world()))
            .filter_map(|peer| Some(peer.shadow.car()?.fuel.litres()))
            .collect();
        litres.sort_by(f32::total_cmp);
        litres
    };
    assert!(on_server(all[0]).iter().all(|&l| (l - full).abs() < 0.01));
    assert!(
        all[k].world().resource::<Held>().0,
        "held for the head start"
    );
    assert!(!all[h].world().resource::<Held>().0);
    let rules = |app: &App| connection(app).view.as_ref().unwrap().rules.clone();
    assert!(rules(all[k]).held_until.is_some() && rules(all[k]).private);
    assert!(rules(all[h]).held_until.is_none() && rules(all[h]).private);
    assert!(!rules(all[k]).ghost_players);
    assert_eq!(rule(all[0], all[h]), ResetRule::Never);
    assert_eq!(
        rule(all[0], all[k]),
        ResetRule::Never,
        "hunters can't reset"
    );
    // A lent car can't be changed: a paint job the hunter's game asks for is refused,
    // and its car is the server's again.
    let lent = car(all[k]).setup.clone();
    let painted = repaint(all[k]);
    assert_ne!(painted, lent.build);
    run(&mut all, 10);
    assert_eq!(
        car(all[k]).setup.build,
        lent.build,
        "the lent car as it was"
    );
    run(&mut all, 140);
    assert!(!all[k].world().resource::<Held>().0, "off they go");
    // The hunted stands still and is caught; both have their own cars back.
    run(&mut all, 60 * 11);
    assert!(!round(all[h]).unwrap().running());
    assert!(
        on_server(all[0])
            .iter()
            .any(|&l| (l - annas_fuel).abs() < 0.01)
    );
    assert!(
        (car(all[1]).fuel.litres() - annas_fuel).abs() < 0.01,
        "Anna's own"
    );
    assert_eq!(
        crate::spec::CarSpec::of(&car(all[1]).setup),
        annas,
        "as it was"
    );
    assert!(
        specs(all[0])
            .iter()
            .all(|spec| spec.as_ref() != Some(&merrow))
    );
    assert_eq!(rule(all[0], all[h]), ResetRule::Road);
}

/// The event view: sent on entering a lobby, not again while it stays the same, none
/// after leaving.
#[test]
fn a_lobby_sends_its_view_once_and_none_after_leaving() {
    use crate::events::round::Action;
    use crate::events::rounds::Rounds;
    let listener = LoopbackListener::default();
    let events = crate::events::parse("hunt 0 0 0 Hunt").unwrap();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(events);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut all = [&mut server, &mut anna];
    run(&mut all, 20);
    let Status::Joined { you } = connection(all[1]).status else {
        panic!("not joined");
    };
    let sent = |server: &App| server.world().resource::<Rounds>().views_sent(you);
    assert_eq!(connection(all[1]).view, None);
    assert_eq!(sent(all[0]), 0, "nothing sent outside a round");
    act(all[1], Action::Enter(0));
    run(&mut all, 5);
    assert!(connection(all[1]).view.is_some(), "a view in the lobby");
    assert!(all[0].world().resource::<Rounds>().view_sent(you).is_some());
    assert_eq!(sent(all[0]), 1);
    run(&mut all, 30);
    assert_eq!(sent(all[0]), 1, "an unchanged view isn't sent again");
    act(all[1], Action::Leave);
    run(&mut all, 5);
    assert_eq!(connection(all[1]).view, None, "none after leaving");
    assert_eq!(sent(all[0]), 2);
    assert!(all[0].world().resource::<Rounds>().view_sent(you).is_none());
}

/// A link whose incoming messages wait while `held` (a game frame too slow for the
/// server's sends), then all come in one frame.
struct Holding {
    link: link::Loopback,
    held: Arc<std::sync::atomic::AtomicBool>,
}

impl link::Link for Holding {
    fn send(&mut self, reliable: bool, message: Vec<u8>) {
        self.link.send(reliable, message);
    }
    fn receive(&mut self) -> Option<Vec<u8>> {
        if self.held.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        self.link.receive()
    }
    fn is_open(&self) -> bool {
        self.link.is_open()
    }
    fn close(&mut self) {
        self.link.close();
    }
}

/// A hunt ending far from its marker, with lent cars, seen by a game whose frame took
/// in two of the server's sends: the other car is moved back to the marker in its own
/// looks, not told gone (as where the round left it) and back at once, which panicked
/// that game (for that on the game's side, see
/// `a_car_gone_and_back_in_one_frame_is_made_anew`).
#[test]
fn a_hunt_ending_far_away_in_one_slow_frame() {
    use crate::events::hunt::{Cars, Settings};
    use crate::events::round::{Action, Game, Phase, Play};
    use std::sync::atomic::{AtomicBool, Ordering};
    let listener = LoopbackListener::default();
    let mut server = hunt_server(&listener);
    let held = Arc::new(AtomicBool::new(false));
    let link = Holding {
        link: listener.connect(),
        held: held.clone(),
    };
    let mut anna = player_over(link, "Anna", Vec2::ZERO, Terrain::flat());
    hunter_of(&mut anna);
    let mut ben = hunter(&listener, "Ben", 3.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 30);
    // Ben's own car looks other than the start car lent him.
    let spec = Box::new(crate::spec::CarSpec::of(&CarSetup::named("vireo.2-0")));
    (all[2].world_mut().resource_mut::<Connection>()).say(&protocol::ToServer::PutSpec { spec });
    run(&mut all, 60);
    let lobby = round(all[1]).expect("in the lobby by stopping on the marker");
    assert_eq!(lobby.players.len(), 2);
    let host = (1..=2)
        .find(|&i| joined(all[i]) == Some(lobby.host))
        .unwrap();
    let settings = Settings {
        head_start: 0,
        cars: Cars::Trim(crate::events::ai::start_trim(&crate::catalogue::builtin())),
        traffic: false,
        ..Settings::default()
    };
    act(all[host], Action::Game(Game::Hunt(settings)));
    act(all[host], Action::Start);
    run(&mut all, 30);
    assert!(round(all[1]).unwrap().running());
    // Both far from the marker, side by side, standing: the hunted is caught there.
    for i in [1, 2] {
        all[i].world_mut().resource_mut::<WantsGhost>().0 = false;
    }
    teleport(all[1], move |car| {
        car.body.position = Vec3::new(1000.0, 0.0, 0.0)
    });
    teleport(all[2], move |car| {
        car.body.position = Vec3::new(1004.0, 0.0, 0.0)
    });
    run(&mut all, 60);
    assert_eq!(remote(all[1]).len(), 1, "Anna sees Ben's car");
    let bens = |app: &mut App| {
        let mut cars = app.world_mut().query_filtered::<Entity, With<RemoteCar>>();
        cars.single(app.world()).unwrap()
    };
    let before = bens(all[1]);
    // Anna's game stalls over the end (from 0.1 s before) and takes in everything sent
    // meanwhile at once.
    let mut frames = 0;
    while round(all[1]).unwrap().running() {
        let now = all[0].world().resource::<Time<Real>>().elapsed_secs_f64();
        if let Phase::Running {
            play: Play::Hunt { slow: Some(since) },
            ..
        } = round(all[1]).unwrap().phase
            && now > since + crate::events::hunt::CAUGHT_TIME - 0.1
        {
            held.store(true, Ordering::Relaxed);
        }
        if held.load(Ordering::Relaxed) {
            // A send every frame meanwhile, so one comes right after the round's end (as
            // every other frame at the server's 60 updates a second).
            all[0].world_mut().resource_mut::<Server>().sent = f64::NEG_INFINITY;
        }
        run(&mut all, 1);
        frames += 1;
        assert!(frames < 60 * 15, "the hunted wasn't caught");
    }
    assert!(held.load(Ordering::Relaxed));
    run(&mut all, 10);
    held.store(false, Ordering::Relaxed);
    run(&mut all, 10);
    let seen = remote(all[1]);
    assert_eq!(seen.len(), 1, "Ben's car, back at the marker");
    assert_eq!(bens(all[1]), before, "moved, not gone and back");
    assert!(seen[0].1.xz().length() < 50.0, "{:?}", seen[0].1);
    let own = Looks::of(&CarSetup::named("vireo.2-0"));
    assert_eq!(
        seen[0].2.as_ref().map(|looks| &looks.build),
        Some(&own.build)
    );
}

fn hunt_settings(app: &App) -> crate::events::hunt::Settings {
    round(app).unwrap().hunt().unwrap().clone()
}

fn last_hunt(app: &App) -> crate::events::hunt::Outcome {
    use crate::events::round::{Outcome, Phase};
    match round(app).unwrap().phase {
        Phase::Lobby {
            last: Some(Outcome::Hunt(outcome)),
        } => outcome,
        phase => panic!("still {phase:?}"),
    }
}

/// The lobby with AI hunters: the traffic stays as the host has it (on, to begin with); their cars
/// chosen, removed; no more than seven or than the server takes; one player and one of them are
/// enough to start.
#[test]
fn a_hunts_lobby_takes_ai_hunters() {
    use super::infected::anna_in_lobby;
    use crate::events::EventKind;
    use crate::events::race::AiDriver;
    use crate::events::view::Act;
    let (mut server, mut anna, _) = anna_in_lobby(EventKind::Hunt, 24);
    let mut all = [&mut server, &mut anna];
    assert!(row(all[1], "Start the hunt").is_none(), "nobody hunts");
    assert!(hunt_settings(all[1]).traffic, "as it begins");
    press(all[1], "Add AI driver");
    run(&mut all, 5);
    let settings = hunt_settings(all[1]);
    assert_eq!((settings.ai.len(), settings.traffic), (1, true));
    assert!(row(all[1], "Start the hunt").is_some_and(|row| row.enabled));
    for on in [false, true] {
        menu_act(all[1], "Traffic", Act::Toggle(on));
        run(&mut all, 5);
        let settings = hunt_settings(all[1]);
        assert_eq!((settings.ai.len(), settings.traffic), (1, on));
    }
    let first = format!("{} (AI)", crate::events::ai::name(0));
    let merrow = trim("merrow.r80");
    menu_act(all[1], &first, Act::Choose(merrow));
    run(&mut all, 5);
    assert_eq!(hunt_settings(all[1]).ai, [AiDriver { trim: merrow }]);
    for _ in 0..8 {
        if row(all[1], "Add AI driver").unwrap().enabled {
            press(all[1], "Add AI driver");
        }
        run(&mut all, 5);
    }
    assert_eq!(hunt_settings(all[1]).ai.len(), 7);
    assert!(!row(all[1], "Add AI driver").unwrap().enabled);
    for left in (0..7).rev() {
        press(all[1], "    Remove");
        run(&mut all, 5);
        let ai = hunt_settings(all[1]).ai;
        assert_eq!(ai.len(), left);
        assert!(ai.iter().all(|driver| driver.trim != merrow), "the first");
    }
    assert!(row(all[1], "Traffic").unwrap().enabled);
    assert!(row(all[1], "Start the hunt").is_none(), "nobody hunts");

    // A server that takes two.
    let (mut server, mut anna, _) = anna_in_lobby(EventKind::Hunt, 2);
    let mut all = [&mut server, &mut anna];
    for _ in 0..3 {
        if row(all[1], "Add AI driver").unwrap().enabled {
            press(all[1], "Add AI driver");
        }
        run(&mut all, 5);
    }
    assert_eq!(hunt_settings(all[1]).ai.len(), 2);
}

/// Whole hunts of a player and AI hunters by both rules: from the marker's parking lot, the hunters
/// held for the head start. Tagged standing some way off; stopped as she drives off; then with
/// her gone the round's over and its cars too.
#[test]
fn ai_hunters_catch_a_player() {
    use super::infected::{anna_in_lobby, position};
    use crate::events::ai::roam::{Desk, Driver, Want};
    use crate::events::hunt::{Catch, Ending, Settings};
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    use crate::input::WheelInput;
    let (mut server, mut anna, _) = anna_in_lobby(crate::events::EventKind::Hunt, 24);
    let event = server.world().resource::<Server>().events()[0].clone();
    let mut all = [&mut server, &mut anna];
    let you = joined(all[1]).unwrap();
    let named = format!("{} (AI)", crate::events::ai::name(0));
    let net = std::sync::Arc::new(crate::events::ai::net::Net::new(
        &Terrain::baked(),
        Default::default(),
        None,
    ));
    for (catch, hunters) in [(Catch::Tag, 1), (Catch::Stop, 3)] {
        let settings = Settings {
            head_start: 8,
            catch,
            traffic: false,
            ai: vec![
                AiDriver {
                    trim: trim("shrike.3-7-tt"),
                };
                hunters
            ],
            ..Settings::default()
        };
        act(all[1], Action::Game(Game::Hunt(settings)));
        run(&mut all, 5);
        press(all[1], "Start the hunt");
        run(&mut all, 10);
        assert!(round(all[1]).unwrap().running());
        all[1].world_mut().resource_mut::<WantsGhost>().0 = false;
        let ids = bots(all[0]);
        assert_eq!(ids.len(), hunters);
        let begins: Vec<Vec2> = ids.iter().map(|&id| position(all[0], id)).collect();
        for &at in begins.iter().chain([&position(all[0], you)]) {
            let near = (event.starts.iter()).any(|(spot, _)| spot.distance(at) < 0.5);
            assert!(near, "{at} is no spot of the parking lot");
        }
        // Tagged, she stands on the lot (nudged on, or she's caught standing); else she drives
        // off along the roads.
        let mut driver = Driver::new(net.clone(), Desk::here(), 0.6);
        let from = position(all[0], you);
        let (mut frames, mut farthest) = (0, 0.0f32);
        while round(all[1]).unwrap().running() {
            if catch == Catch::Stop {
                driver.want(Some(Want::To {
                    at: event.at + Vec2::new(0.0, 3000.0),
                    stop: false,
                }));
                let mut mine = car(all[1]);
                let sense = crate::events::ai::Sense {
                    others: &[],
                    traffic: &[],
                    resets: false,
                    taken: false,
                    now: 0.0,
                    terrain: None,
                };
                let gear = mine.drivetrain.selected_gear();
                let input = [(); 2].map(|()| driver.drive(&mut mine, &sense))[1];
                let mut wheel = all[1].world_mut().resource_mut::<WheelInput>();
                wheel.throttle = Some(input.throttle);
                wheel.brake = Some(input.brake);
                wheel.steer = Some(input.steer);
                wheel.shift_up = gear < 1 && frames % 30 == 0;
            } else if frames % 300 == 299 {
                teleport(all[1], |car| {
                    car.body.velocity = car.body.rotation * Vec3::NEG_Z * 4.0;
                });
            }
            run(&mut all, 1);
            frames += 1;
            farthest = farthest.max(position(all[0], you).distance(from));
            if frames == 60 * 7 {
                for (&id, &begins) in ids.iter().zip(&begins) {
                    let far = position(all[0], id).distance(begins);
                    assert!(far < 0.5, "held, it went {far} m");
                }
            }
            assert!(frames < 60 * 200, "not caught by {catch:?}");
        }
        if catch == Catch::Stop {
            assert!(farthest > 80.0, "she only got {farthest} m");
        }
        let ending = last_hunt(all[1]).ending;
        println!("{ending:?} after {} s", frames / 60);
        match (&ending, catch) {
            (Ending::Tagged { by, .. }, Catch::Tag) => assert_eq!(*by, named),
            (Ending::Caught { .. }, Catch::Stop) => {}
            _ => panic!("{ending:?}"),
        }
        let mut wheel = all[1].world_mut().resource_mut::<WheelInput>();
        (wheel.throttle, wheel.brake, wheel.steer) = (None, None, None);
        run(&mut all, 60);
        assert!(bots(all[0]).is_empty(), "gone with the round");
    }
    // The hunted is the only player: gone, it's over.
    press(all[1], "Start the hunt");
    run(&mut all, 30);
    assert_eq!(bots(all[0]).len(), 3);
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert!(bots(all[0]).is_empty(), "nobody's round goes on");
}

/// A player's hunter leaving doesn't end the hunt while an AI car hunts; the hunted leaving does,
/// and its AI cars are gone.
#[test]
fn a_hunt_goes_on_with_only_ai_hunters() {
    use super::infected::anna_in_lobby;
    use crate::events::hunt::{Ending, Settings};
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    let (mut server, mut anna, listener) = anna_in_lobby(crate::events::EventKind::Hunt, 24);
    let marker = car(&mut anna).body.position.xz();
    let mut ben = player_on(&listener, "Ben", marker, Terrain::baked());
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    let settings = Settings {
        traffic: false,
        ai: vec![AiDriver { trim: 0 }; 2],
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Hunt(settings.clone())));
    act(all[1], Action::Start);
    run(&mut all, 30);
    act(all[2], Action::Leave);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running(), "two AI cars hunt");
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert!(bots(all[0]).is_empty(), "nobody's round goes on");
    // With a player's hunter left: back in the lobby, how it ended.
    for i in [1, 2] {
        act(all[i], Action::Lobby(0));
        run(&mut all, 10);
    }
    act(all[1], Action::Game(Game::Hunt(settings)));
    act(all[1], Action::Start);
    run(&mut all, 30);
    assert!(round(all[2]).unwrap().running());
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert_eq!(last_hunt(all[2]).ending, Ending::HuntedLeft);
    assert!(bots(all[0]).is_empty(), "gone with the round");
}

/// The host says who is hunted, by the rows: an AI car (the host stays it, a hunter then), or
/// another player, who gets the lobby with it. The one chosen gone, it's the host again.
#[test]
fn the_host_chooses_who_is_hunted() {
    use super::infected::anna_in_lobby;
    use crate::events::round::Action;
    use crate::events::view::RowKind;
    let (mut server, mut anna, listener) = anna_in_lobby(crate::events::EventKind::Hunt, 24);
    let marker = car(&mut anna).body.position.xz();
    let mut ben = player_on(&listener, "Ben", marker, Terrain::baked());
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    let you = |app: &App| joined(app).unwrap();
    let (anna_id, ben_id) = (you(all[1]), you(all[2]));
    // Who has which part, by the rows a player sees.
    let parts = |app: &App| -> Vec<(String, String)> {
        (menu(app).unwrap().rows.iter())
            .filter_map(|row| match &row.kind {
                RowKind::Button { label, detail } => Some((label, detail)),
                RowKind::Info { label, value } => Some((label, value)),
                _ => None,
            })
            .filter(|(_, part)| ["hunted", "hunter"].contains(&part.as_str()))
            .map(|(label, part)| (label.trim().to_string(), part.clone()))
            .collect()
    };
    let part = |label: &str, part: &str| (label.to_string(), part.to_string());
    let name = crate::events::ai::name;
    assert_eq!(parts(all[1]), [part("Anna (you)", "hunted")]);
    // One player and an AI car, either way round.
    for _ in 0..2 {
        press(all[1], "Add AI driver");
        run(&mut all, 5);
    }
    let ask = part("Make them the hunted", "hunter");
    let hunted_by_ai = [part("Anna (you)", "hunted"), ask.clone(), ask.clone()];
    assert_eq!(parts(all[1]), hunted_by_ai);
    assert!(row(all[1], "Start the hunt").is_some());
    press(all[1], "    Make them the hunted");
    run(&mut all, 5);
    assert_eq!(hunt_settings(all[1]).ai_hunted, Some(0));
    assert_eq!(
        parts(all[1]),
        [
            part("Anna (you): be the hunted", "hunter"),
            part(&name(0), "hunted"),
            ask.clone()
        ]
    );
    assert!(row(all[1], "Start the hunt").is_some());
    // Back to herself; then the second one, which stays it as the first is removed; removed too,
    // it's her.
    press(all[1], "Anna (you): be the hunted");
    run(&mut all, 5);
    assert_eq!(parts(all[1]), hunted_by_ai);
    press(all[1], "    Make them the hunted");
    run(&mut all, 5);
    // (The only one left to ask is the second's.)
    press(all[1], "    Make them the hunted");
    run(&mut all, 5);
    assert_eq!(hunt_settings(all[1]).ai_hunted, Some(1));
    press(all[1], "    Remove");
    run(&mut all, 5);
    let settings = hunt_settings(all[1]);
    assert_eq!((settings.ai.len(), settings.ai_hunted), (1, Some(0)));
    press(all[1], "    Remove");
    run(&mut all, 5);
    assert_eq!(parts(all[1]), [part("Anna (you)", "hunted")]);
    assert!(
        row(all[1], "Start the hunt").is_none(),
        "nobody to play with"
    );
    // With an AI car hunted a second player hunts; who isn't the host only sees who's what.
    press(all[1], "Add AI driver");
    run(&mut all, 5);
    press(all[1], "    Make them the hunted");
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    assert_eq!(
        parts(all[2]),
        [
            part("Anna", "hunter"),
            part("Ben (you)", "hunter"),
            part(&name(0), "hunted")
        ]
    );
    let text = format!("{:?}", menu(all[2]).unwrap());
    assert!(text.contains("Waiting for Anna to start"), "{text}");
    assert!(text.contains("Anna sets these"), "{text}");
    act(all[2], Action::Host(ben_id));
    run(&mut all, 5);
    assert_eq!(hunt_settings(all[1]).ai_hunted, Some(0));
    assert_eq!(round(all[1]).unwrap().host, anna_id, "not Ben's to take");
    // Another player: they get the lobby too, the AI car hunts. Gone, both parts are the next's.
    press(all[1], "Ben: make them the hunted");
    run(&mut all, 5);
    let lobby = round(all[1]).unwrap();
    assert_eq!((lobby.host, lobby.hunted()), (ben_id, Some(ben_id)));
    let settings = hunt_settings(all[1]);
    assert_eq!((settings.ai.len(), settings.ai_hunted), (1, None));
    assert_eq!(
        parts(all[2]),
        [
            part("Anna: make them the hunted", "hunter"),
            part("Ben (you)", "hunted"),
            ask.clone()
        ]
    );
    assert!(row(all[1], "Start the hunt").is_none());
    assert!(row(all[2], "Start the hunt").is_some());
    act(all[2], Action::Leave);
    run(&mut all, 5);
    let lobby = round(all[1]).unwrap();
    assert_eq!((lobby.host, lobby.hunted()), (anna_id, Some(anna_id)));
    // The host gone, the next player hosts and the AI car stays the hunted.
    press(all[1], "    Make them the hunted");
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    act(all[1], Action::Leave);
    run(&mut all, 5);
    let lobby = round(all[2]).unwrap();
    assert_eq!(lobby.host, ben_id);
    assert_eq!(hunt_settings(all[2]).ai_hunted, Some(0));
    assert!(row(all[2], "Start the hunt").is_some());
}

/// A hunt of Anna's after an AI car, running, with `hunters` AI cars hunting beside her: the server,
/// Anna, the hunted's id, and where the round's cars began.
fn after_an_ai_car(
    settings: crate::events::hunt::Settings,
    hunters: usize,
) -> (App, App, LoopbackListener, protocol::PlayerId) {
    use crate::events::hunt::Settings;
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    let (mut server, mut anna, listener) =
        super::infected::anna_in_lobby(crate::events::EventKind::Hunt, 24);
    let settings = Settings {
        ai: vec![
            AiDriver {
                trim: trim("vireo.2-0"),
            };
            1 + hunters
        ],
        ai_hunted: Some(0),
        ..settings
    };
    act(&mut anna, Action::Game(Game::Hunt(settings)));
    run(&mut [&mut server, &mut anna], 5);
    press(&mut anna, "Start the hunt");
    run(&mut [&mut server, &mut anna], 10);
    let running = round(&anna).unwrap();
    assert!(running.running());
    let hunted = running.hunted().unwrap();
    assert!(bots(&mut server).contains(&hunted));
    anna.world_mut().resource_mut::<WantsGhost>().0 = false;
    (server, anna, listener, hunted)
}

/// The velocity of a player's car as the server has it.
fn velocity(server: &mut App, id: protocol::PlayerId) -> f32 {
    let world = server.world_mut();
    let mut peers = world.query::<&server::Peer>();
    let peer = peers.iter(world).find(|peer| peer.id == id).unwrap();
    peer.shadow.latest().unwrap().body.velocity.length()
}

/// An AI car hunted by a player who stands: gone from the lot by the head start's end, it's never
/// slow for long and gets away.
#[test]
fn an_ai_car_gets_away() {
    use super::infected::position;
    use crate::car::ResetRule;
    use crate::events::hunt::{CAUGHT_SPEED, CAUGHT_TIME, Ending, Settings};
    let settings = Settings {
        head_start: 10,
        duration: 90,
        ..Settings::default()
    };
    let (mut server, mut anna, _, hunted) = after_an_ai_car(settings, 0);
    let mut all = [&mut server, &mut anna];
    let begins = position(all[0], hunted);
    let bar = format!("{:?}", connection(all[1]).view.as_ref().unwrap().hud);
    let named = format!("{} (AI)", crate::events::ai::name(0));
    assert!(bar.contains(&format!("Hunt {named}!")), "{bar}");
    assert!(
        all[1].world().resource::<crate::car::Held>().0,
        "she's held"
    );
    let world = all[0].world_mut();
    let mut peers = world.query::<&server::Peer>();
    let peer = peers.iter(world).find(|peer| peer.id == hunted).unwrap();
    assert_eq!(peer.shadow.rule, ResetRule::Never);
    run(&mut all, 60 * 10);
    let at = position(all[0], hunted);
    let on_lot = (all[0].world().resource::<Terrain>()).lot_at(at).is_some();
    let off = at.distance(begins);
    assert!(!on_lot && off > 30.0, "{off} m from its spot at {at}");
    let (mut slow, mut longest, mut frames) = (0, 0, 0);
    // Its car goes with the round.
    while round(all[1]).unwrap().running() && bots(all[0]).contains(&hunted) {
        slow = if velocity(all[0], hunted) < CAUGHT_SPEED {
            slow + 1
        } else {
            0
        };
        longest = longest.max(slow);
        run(&mut all, 1);
        frames += 1;
        assert!(frames < 60 * 100);
    }
    run(&mut all, 10);
    println!("slow for {:.1} s at most", longest as f32 / 60.0);
    assert!(
        (longest as f64) < CAUGHT_TIME * 60.0 / 2.0,
        "{longest} frames"
    );
    let outcome = last_hunt(all[1]);
    assert_eq!((outcome.hunted, outcome.ending), (named, Ending::Escaped));
}

/// Touched by a player's car, an AI car is tagged by them; the round's cars are gone, the lobby as
/// it was.
#[test]
fn an_ai_car_is_tagged_by_a_player() {
    use crate::events::hunt::{Ending, Settings};
    let settings = Settings {
        head_start: 6,
        ..Settings::default()
    };
    let (mut server, mut anna, _, hunted) = after_an_ai_car(settings, 0);
    let mut all = [&mut server, &mut anna];
    run(&mut all, 60 * 9);
    assert!(round(all[1]).unwrap().running());
    for _ in 0..40 {
        if !round(all[1]).unwrap().running() {
            break;
        }
        // Right behind it, at its speed and a little more.
        let world = all[0].world_mut();
        let mut peers = world.query::<&server::Peer>();
        let peer = peers.iter(world).find(|peer| peer.id == hunted).unwrap();
        let theirs = peer.shadow.latest().unwrap().body.clone();
        teleport(all[1], move |car| {
            car.body.rotation = theirs.rotation;
            car.body.velocity = theirs.velocity + theirs.rotation * Vec3::NEG_Z * 4.0;
            car.body.position = theirs.position + theirs.rotation * Vec3::Z * 5.0;
        });
        run(&mut all, 30);
    }
    let outcome = last_hunt(all[1]);
    assert!(
        matches!(&outcome.ending, Ending::Tagged { by, .. } if by == "Anna"),
        "{outcome:?}"
    );
    assert_eq!(
        outcome.hunted,
        format!("{} (AI)", crate::events::ai::name(0))
    );
    run(&mut all, 30);
    assert!(bots(all[0]).is_empty());
    let lobby = round(all[1]).unwrap();
    assert_eq!(lobby.hunt().unwrap().ai_hunted, Some(0));
    assert!(row(all[1], "Start the hunt").is_some());
}

/// AI cars on both sides and two players hunting with them: the AI hunters go after the hunted;
/// a player leaving, it goes on; with the last one gone it's over.
#[test]
fn ai_cars_hunt_an_ai_car() {
    use super::infected::position;
    use crate::events::hunt::{Catch, Settings};
    use crate::events::round::Action;
    let settings = Settings {
        head_start: 5,
        catch: Catch::Stop,
        ..Settings::default()
    };
    let (mut server, mut anna, _, hunted) = after_an_ai_car(settings.clone(), 2);
    let mut all = [&mut server, &mut anna];
    let ids = bots(all[0]);
    assert_eq!(ids.len(), 3);
    let begins: Vec<Vec2> = ids.iter().map(|&id| position(all[0], id)).collect();
    run(&mut all, 60 * 4);
    for (&id, begins) in ids.iter().zip(&begins) {
        let far = position(all[0], id).distance(*begins);
        assert!(if id == hunted { far > 5.0 } else { far < 0.5 }, "{far} m");
    }
    run(&mut all, 60 * 21);
    if round(all[1]).unwrap().running() {
        for (&id, begins) in ids.iter().zip(&begins) {
            let far = position(all[0], id).distance(*begins);
            assert!(far > 40.0, "{far} m");
        }
    }
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert!(bots(all[0]).is_empty(), "nobody's round goes on");

    // Two players hunt it.
    let (mut server, mut anna, listener) =
        super::infected::anna_in_lobby(crate::events::EventKind::Hunt, 24);
    let marker = car(&mut anna).body.position.xz();
    let mut ben = player_on(&listener, "Ben", marker, Terrain::baked());
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    act(all[2], Action::Lobby(0));
    press(all[1], "Add AI driver");
    run(&mut all, 5);
    press(all[1], "    Make them the hunted");
    run(&mut all, 5);
    press(all[1], "Start the hunt");
    run(&mut all, 30);
    assert!(round(all[1]).unwrap().running());
    act(all[2], Action::Leave);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running(), "Anna hunts on");
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert!(bots(all[0]).is_empty());
}

/// A hunt of AI cars among the normal traffic, as the server runs it: the hunted gets away from
/// three hunters or doesn't, but none of them drives into the traffic so its engine goes off.
#[test]
fn ai_cars_hunt_among_traffic() {
    use super::infected::{among_traffic, anna_in_lobby_with};
    use crate::events::hunt::Settings;
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    let traffic = |server: &mut App| {
        server.add_plugins(crate::traffic::TrafficPlugin);
    };
    let (mut server, mut anna, _) = anna_in_lobby_with(crate::events::EventKind::Hunt, 24, traffic);
    let settings = Settings {
        head_start: 8,
        ai: vec![
            AiDriver {
                trim: trim("vireo.2-0"),
            };
            4
        ],
        ai_hunted: Some(0),
        ..Settings::default()
    };
    assert!(settings.traffic, "as it begins");
    act(&mut anna, Action::Game(Game::Hunt(settings)));
    run(&mut [&mut server, &mut anna], 5);
    press(&mut anna, "Start the hunt");
    among_traffic(&mut server, &mut anna, 4, 60);
}
