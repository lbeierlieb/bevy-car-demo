//! Infected.

use super::*;
use crate::events::view::Rgba;

/// The events with Infected at the origin, fenced in to a square, with road spots of its
/// own (the test's flat map has no roads to find them on).
fn infected_events() -> Vec<crate::events::Event> {
    let mut events = crate::events::parse(
        "infected 0 0 0 Tag\n  area -100 -100\n  area 100 -100\n  area 100 100\n  area -100 100",
    )
    .unwrap();
    let area = events[0].area.as_mut().unwrap();
    area.spots = vec![
        (Vec2::new(0.0, 0.0), 0.0),
        (Vec2::new(12.0, 0.0), 0.0),
        (Vec2::new(-40.0, 30.0), 0.0),
    ];
    events
}

/// The colour of the name tag over the other car a player sees.
fn tag_color(app: &mut App) -> crate::events::view::Rgba {
    let mut tags = app.world_mut().query::<&crate::net::client::Tag>();
    let tags: Vec<_> = tags.iter(app.world()).map(|tag| tag.0.color).collect();
    assert_eq!(tags.len(), 1, "one other car");
    tags[0]
}

/// The tints a player's game shows: its own car's, and the other car's.
fn tints(app: &mut App) -> (Option<Rgba>, Option<Rgba>) {
    use crate::looks::Tint;
    let mut ours = app
        .world_mut()
        .query_filtered::<Option<&Tint>, With<crate::car::Car>>();
    let ours: Vec<_> = ours.iter(app.world()).map(|t| t.map(|t| t.0)).collect();
    let mut others = app
        .world_mut()
        .query_filtered::<Option<&Tint>, With<RemoteCar>>();
    let others: Vec<_> = others.iter(app.world()).map(|t| t.map(|t| t.0)).collect();
    assert_eq!((ours.len(), others.len()), (1, 1), "our car and one other");
    (ours[0], others[0])
}

/// How many stings a player's game played.
fn stung(app: &App) -> u32 {
    app.world()
        .resource::<crate::audio::effects::Effects>()
        .stung()
}

/// A round of Infected: two players in the lobby, the start inside the area, the fence
/// solid on the server, a car out of the area put back in, R to a road inside; after the
/// spread time one infected at random (their name tags coloured, their car tinted in
/// every game, a sting heard in both), and touching the other infects them: everyone infected, it's over (no
/// tints left). Then again, and the infected one
/// leaving: the clean one won.
#[test]
fn infected_spreads_by_touch() {
    use crate::car::ResetRule;
    use crate::events::infected::{CLEAN_COLOR, Ending, INFECTED_COLOR, INFECTED_TINT, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::events::view::Rgba;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(infected_events());
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 6.0);
    // Their stings counted, heard from a camera by the area's middle.
    for app in [&mut anna, &mut ben] {
        app.insert_resource(crate::audio::effects::Effects::unheard())
            .init_resource::<crate::audio::SoundSettings>()
            .add_systems(PostUpdate, crate::audio::sting::cue);
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::default()));
    }
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    let id = |app: &App| match connection(app).status {
        Status::Joined { you } => you,
        _ => panic!("not joined"),
    };
    let (anna_id, ben_id) = (id(all[1]), id(all[2]));
    act(all[1], Action::Enter(0));
    run(&mut all, 5);
    act(all[2], Action::Enter(0));
    run(&mut all, 5);
    let lobby = round(all[2]).expect("Ben is in the lobby");
    assert_eq!(lobby.players, [anna_id, ben_id]);
    assert!(row(all[2], "Start").is_none(), "only the host starts");
    let settings = Settings {
        spread: 10,
        traffic: false,
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Infected(settings.clone())));
    run(&mut all, 5);
    assert_eq!(round(all[2]).unwrap().game, Game::Infected(settings));
    press(all[1], "Start");
    run(&mut all, 30);
    assert!(round(all[1]).unwrap().running());
    for i in [1, 2] {
        all[i].world_mut().resource_mut::<WantsGhost>().0 = false;
    }
    // Nobody infected yet: white tags, no tints, the fence in the world and on the
    // server.
    assert_eq!(tag_color(all[1]), Rgba::WHITE);
    assert_eq!(tints(all[1]), (None, None));
    assert_eq!((stung(all[1]), stung(all[2])), (0, 0));
    let view = connection(all[1]).view.clone().unwrap();
    assert!(view.rules.private && view.rules.held_until.is_none());
    let fence = infected_events()[0].area.as_ref().unwrap().fence.len();
    assert_eq!(view.objects.len(), fence);
    {
        let mut peers = all[0].world_mut().query::<&server::Peer>();
        assert!(
            peers
                .iter(all[0].world())
                .all(|p| p.shadow.barriers.is_some()),
            "the fence is solid on the server"
        );
    }
    // R goes to the road spot inside nearest the car.
    assert!(matches!(rule(all[0], all[1]), ResetRule::Spot(..)));
    // A car over the fence is put back inside.
    teleport(all[2], move |car| {
        car.body.position = Vec3::new(150.0, 0.5, 0.0)
    });
    run(&mut all, 20);
    let at = car(all[2]).body.position.xz();
    assert!(
        at.x.abs() < 100.0 && at.y.abs() < 100.0,
        "back inside: {at}"
    );
    // Apart for the spread time; then one of them is infected.
    teleport(all[2], move |car| {
        car.body.position = Vec3::new(-40.0, 0.5, 30.0);
        car.body.velocity = Vec3::ZERO;
    });
    run(&mut all, 60 * 10);
    let spread = round(all[1]).unwrap();
    let Phase::Running {
        play: crate::events::round::Play::Infected(spread),
        ..
    } = spread.phase
    else {
        panic!("{:?}", spread.phase);
    };
    assert_eq!(spread.infections.len(), 1, "{spread:?}");
    let first = spread.infections[0].whom;
    let (sick, well) = if first == anna_id { (1, 2) } else { (2, 1) };
    run(&mut all, 10);
    assert_eq!(tag_color(all[well]), INFECTED_COLOR);
    assert_eq!(tag_color(all[sick]), CLEAN_COLOR);
    let sick_tint = Some(INFECTED_TINT);
    assert_eq!(tints(all[sick]), (sick_tint, None));
    assert_eq!(tints(all[well]), (None, sick_tint));
    // The infected hears it in their car, the other from theirs 50 m off.
    assert_eq!((stung(all[1]), stung(all[2])), (1, 1));
    // The infected car into the clean one: everyone infected, it's over.
    let at = car(all[well]).body.position;
    teleport(all[sick], move |car| car.body.position = at + Vec3::X * 1.5);
    run(&mut all, 20);
    let after = round(all[1]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Infected(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(outcome.ending, Ending::AllInfected);
    let names = ["", "Anna", "Ben"];
    assert_eq!(
        outcome
            .last
            .as_ref()
            .map(|(whom, by, _)| (whom.as_str(), by.as_str())),
        Some((names[well], names[sick]))
    );
    assert_eq!(after.players.len(), 2, "both in the lobby");
    for i in [1, 2] {
        assert_eq!(tints(all[i]), (None, None));
    }
    // Again; once one is infected, they leave: the clean one won.
    run(&mut all, 30);
    act(all[1], Action::Start);
    run(&mut all, 60 * 10 + 20);
    let spread = round(all[1]).unwrap().spread().cloned().expect("running");
    let first = spread.infections[0].whom;
    let leaving = if first == anna_id { 1 } else { 2 };
    act(all[leaving], Action::Leave);
    run(&mut all, 10);
    let stays = 3 - leaving;
    let after = round(all[stays]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Infected(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(outcome.ending, Ending::InfectedLeft);
    assert_eq!(outcome.clean, [names[stays]]);
}

/// The server with Gerach's Infected on Gerach, and Anna in its lobby.
fn anna_in_gerachs_lobby(ai_cars: usize) -> (App, App, LoopbackListener) {
    anna_in_lobby(crate::events::EventKind::Infected, ai_cars)
}

/// The server with Gerach's event of this `kind` on Gerach, and Anna in its lobby.
pub(super) fn anna_in_lobby(
    kind: crate::events::EventKind,
    ai_cars: usize,
) -> (App, App, LoopbackListener) {
    anna_in_lobby_with(kind, ai_cars, |_| ())
}

/// The same, the server with `more`.
pub(super) fn anna_in_lobby_with(
    kind: crate::events::EventKind,
    ai_cars: usize,
    more: impl FnOnce(&mut App),
) -> (App, App, LoopbackListener) {
    use crate::events::round::Action;
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    let terrain = Terrain::baked();
    let mut events = crate::events::parse(crate::events::LIST).unwrap();
    events.retain(|event| event.kind == kind);
    crate::events::resolve(&mut events, &terrain).unwrap();
    let marker = events[0].at;
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    let mut with = Server::new(listener.clone())
        .with_spawn(Spawn {
            at: marker,
            heading: None,
        })
        .with_ai_cars(ai_cars);
    with.trust_placements = true;
    with.set_events(events.clone());
    server.add_plugins(ServerPlugin).insert_resource(with);
    more(&mut server);
    let mut anna = player_on(&listener, "Anna", marker, terrain);
    anna.add_plugins(LobbyPlugin)
        .init_resource::<crate::car::Held>()
        .insert_resource(choosing())
        .insert_resource(Events {
            list: vec![Placed {
                event: events[0].listed(),
                marker,
            }],
        });
    run(&mut [&mut server, &mut anna], 20);
    act(&mut anna, Action::Lobby(0));
    run(&mut [&mut server, &mut anna], 5);
    (server, anna, listener)
}

fn infected_settings(app: &App) -> crate::events::infected::Settings {
    round(app).unwrap().infected().unwrap().clone()
}

/// The lobby with AI cars: added, their cars chosen, removed; no more than seven or than the
/// server takes; with traffic or without, as the host has it; one player and one AI car are enough
/// to start.
#[test]
fn infecteds_lobby_takes_ai_cars() {
    use crate::events::race::AiDriver;
    use crate::events::view::Act;
    let (mut server, mut anna, _) = anna_in_gerachs_lobby(24);
    let mut all = [&mut server, &mut anna];
    assert!(row(all[1], "Start").is_none(), "nobody to play with");
    menu_act(all[1], "Traffic", Act::Toggle(true));
    run(&mut all, 5);
    assert!(infected_settings(all[1]).traffic);
    press(all[1], "Add AI driver");
    run(&mut all, 5);
    let settings = infected_settings(all[1]);
    assert_eq!((settings.ai.len(), settings.traffic), (1, true));
    assert!(row(all[1], "Start").is_some_and(|row| row.enabled));
    menu_act(all[1], "Traffic", Act::Toggle(false));
    run(&mut all, 5);
    let settings = infected_settings(all[1]);
    assert_eq!((settings.ai.len(), settings.traffic), (1, false));
    // Its car, as in a race's lobby.
    let first = format!("{} (AI)", crate::events::ai::name(0));
    let merrow = trim("merrow.r80");
    menu_act(all[1], &first, Act::Choose(merrow));
    run(&mut all, 5);
    assert_eq!(infected_settings(all[1]).ai, [AiDriver { trim: merrow }]);
    // Seven at most.
    for _ in 0..8 {
        if row(all[1], "Add AI driver").unwrap().enabled {
            press(all[1], "Add AI driver");
        }
        run(&mut all, 5);
    }
    assert_eq!(infected_settings(all[1]).ai.len(), 7);
    assert!(!row(all[1], "Add AI driver").unwrap().enabled);
    // (The first of the list's.)
    press(all[1], "    Remove");
    run(&mut all, 5);
    let left = infected_settings(all[1]).ai;
    assert_eq!(left.len(), 6);
    assert!(left.iter().all(|driver| driver.trim != merrow));

    // A server that takes two.
    let (mut server, mut anna, _) = anna_in_gerachs_lobby(2);
    let mut all = [&mut server, &mut anna];
    for _ in 0..3 {
        if row(all[1], "Add AI driver").unwrap().enabled {
            press(all[1], "Add AI driver");
        }
        run(&mut all, 5);
    }
    assert_eq!(infected_settings(all[1]).ai.len(), 2);
}

/// How the round Anna's in goes: who's infected, by whom.
fn infections(app: &App) -> Vec<crate::events::infected::Infection> {
    round(app)
        .and_then(|round| round.spread().cloned())
        .map(|spread| spread.infections)
        .unwrap_or_default()
}

fn last_infected(app: &App) -> crate::events::infected::Outcome {
    use crate::events::round::{Outcome, Phase};
    match round(app).unwrap().phase {
        Phase::Lobby {
            last: Some(Outcome::Infected(outcome)),
        } => outcome,
        phase => panic!("still {phase:?}"),
    }
}

/// Whole rounds with one player and an AI car: from the parking lot; picked, it catches the
/// player's standing car by itself; clean, it's caught by the player's; and with the player gone
/// the round's over and its car too. (By lot which it is: rounds until both have been.)
#[test]
fn infected_is_played_by_ai_cars() {
    use crate::events::infected::{Ending, Settings};
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    let (mut server, mut anna, _) = anna_in_gerachs_lobby(24);
    let event = server.world().resource::<Server>().events()[0].clone();
    let mut all = [&mut server, &mut anna];
    let Status::Joined { you } = connection(all[1]).status else {
        panic!("not joined");
    };
    let settings = Settings {
        spread: 20,
        traffic: false,
        ai: vec![AiDriver {
            trim: trim("vireo.2-0"),
        }],
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Infected(settings)));
    run(&mut all, 5);
    let named = format!("{} (AI)", crate::events::ai::name(0));
    let area = event.area.as_ref().unwrap();
    let (mut caught, mut catches) = (false, false);
    for _ in 0..12 {
        press(all[1], "Start");
        run(&mut all, 10);
        assert!(
            round(all[1]).unwrap().running(),
            "one player and one AI car"
        );
        all[1].world_mut().resource_mut::<WantsGhost>().0 = false;
        let ids = bots(all[0]);
        assert_eq!(ids.len(), 1);
        for id in [you, ids[0]] {
            let at = position(all[0], id);
            let near = (area.starts.iter()).any(|(spot, _)| spot.distance(at) < 0.5);
            assert!(near, "{at} is no spot of the parking lot");
        }
        // Off it goes while Anna stands.
        run(&mut all, 60 * 20 - 20);
        assert!(infections(all[1]).is_empty());
        let away = position(all[0], ids[0]).distance(position(all[0], you));
        assert!(away > 40.0, "it spread {away} m");
        run(&mut all, 30);
        let first = infections(all[1])[0].clone();
        let mut frames = 0;
        if first.whom == you {
            // Anna into it: on its way beside it, as fast as it goes.
            let there = body(all[0], ids[0]);
            teleport(all[1], move |car| {
                car.body.position = there.position + there.rotation * Vec3::X;
                car.body.rotation = there.rotation;
                car.body.velocity = there.velocity;
            });
            caught = true;
        } else {
            assert_eq!(first.name, named);
            catches = true;
        }
        while round(all[1]).unwrap().running() {
            run(&mut all, 30);
            frames += 30;
            assert!(frames < 60 * 90, "still running: {:?}", infections(all[1]));
            if let Some(&id) = bots(all[0]).first() {
                assert!(area.contains(position(all[0], id)));
            }
        }
        let outcome = last_infected(all[1]);
        assert_eq!(outcome.ending, Ending::AllInfected);
        let last = outcome.last.unwrap();
        let (whom, by) = if first.whom == you {
            (&*named, "Anna")
        } else {
            ("Anna", &*named)
        };
        assert_eq!((&*last.0, &*last.1), (whom, by));
        println!("{} infected {} after {:.0} s", last.1, last.0, last.2);
        run(&mut all, 10);
        assert!(bots(all[0]).is_empty(), "gone with the round");
        if caught && catches {
            break;
        }
    }
    assert!(caught && catches, "both infected and clean");
    // Nobody but AI cars left: over.
    press(all[1], "Start");
    run(&mut all, 30);
    assert_eq!(bots(all[0]).len(), 1);
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert!(bots(all[0]).is_empty(), "nobody's round goes on");
}

/// Where a player's car is on the server.
pub(super) fn position(server: &mut App, id: protocol::PlayerId) -> Vec2 {
    body(server, id).position.xz()
}

/// How a player's car is there and moves.
fn body(server: &mut App, id: protocol::PlayerId) -> crate::physics::rigid_body::RigidBody {
    let world = server.world_mut();
    let mut peers = world.query::<&server::Peer>();
    let peer = peers.iter(world).find(|peer| peer.id == id).unwrap();
    peer.shadow.latest().unwrap().body.clone()
}

/// An infected player leaving doesn't end the round while an AI car is infected and a player
/// clean; it's over once only AI cars are left.
#[test]
fn infected_goes_on_while_an_ai_car_is_infected() {
    use crate::events::infected::Settings;
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    let (mut server, mut anna, listener) = anna_in_gerachs_lobby(24);
    let marker = car(&mut anna).body.position.xz();
    let mut ben = player_on(&listener, "Ben", marker, Terrain::baked());
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    let settings = Settings {
        spread: 10,
        traffic: false,
        ai: vec![AiDriver { trim: 0 }; 2],
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Infected(settings)));
    run(&mut all, 5);
    press(all[1], "Start");
    run(&mut all, 60 * 10 + 30);
    for i in [1, 2] {
        all[i].world_mut().resource_mut::<WantsGhost>().0 = false;
    }
    let first = infections(all[1])[0].whom;
    let ids = bots(all[0]);
    // One player and an AI car infected: whichever was first into one of the other kind.
    let leaves = if joined(all[1]) == Some(first) { 1 } else { 2 };
    let stays = 3 - leaves;
    let car = if ids.contains(&first) { first } else { ids[0] };
    let at = position(all[0], car);
    teleport(all[leaves], move |car| {
        car.body.position.x = at.x + 1.0;
        car.body.position.z = at.y;
    });
    run(&mut all, 20);
    let so_far: Vec<_> = infections(all[1]).iter().map(|i| i.whom).collect();
    assert!(so_far.contains(&car), "{so_far:?}");
    assert!(so_far.contains(&joined(all[leaves]).unwrap()), "{so_far:?}");
    act(all[leaves], Action::Leave);
    run(&mut all, 10);
    assert!(
        round(all[stays]).unwrap().running(),
        "an AI car is infected"
    );
    act(all[stays], Action::Leave);
    run(&mut all, 10);
    assert!(bots(all[0]).is_empty(), "nobody's round goes on");
}

/// Infected with AI cars among the normal traffic, as the server runs it: nobody's engine goes off
/// for driving into it.
#[test]
fn ai_cars_play_infected_among_traffic() {
    use crate::events::infected::Settings;
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    let traffic = |server: &mut App| {
        server.add_plugins(crate::traffic::TrafficPlugin);
    };
    let kind = crate::events::EventKind::Infected;
    let (mut server, mut anna, _) = anna_in_lobby_with(kind, 24, traffic);
    let settings = Settings {
        spread: 45,
        traffic: true,
        ai: vec![
            AiDriver {
                trim: trim("vireo.2-0"),
            };
            4
        ],
        ..Settings::default()
    };
    act(&mut anna, Action::Game(Game::Infected(settings)));
    run(&mut [&mut server, &mut anna], 5);
    press(&mut anna, "Start");
    among_traffic(&mut server, &mut anna, 4, 80);
}

/// Runs a round with so many AI cars for `seconds` or until it's over: there's traffic by them, and
/// no engine of theirs goes off beside a traffic car.
pub(super) fn among_traffic(server: &mut App, anna: &mut App, ai: usize, seconds: usize) {
    use crate::traffic::TrafficCar;
    /// A traffic car's middle this near (m) may be the one it hit; this near they meet.
    const BY: f32 = 7.0;
    const MEET: f32 = 15.0;
    run(&mut [&mut *server, &mut *anna], 10);
    let ids = bots(server);
    assert_eq!(ids.len(), ai);
    let mut ran = vec![false; ai];
    let (mut met, mut most, mut frames) = (std::collections::HashSet::new(), 0, 0);
    while frames < 60 * seconds && round(anna).unwrap().running() {
        run(&mut [&mut *server, &mut *anna], 1);
        frames += 1;
        let world = server.world_mut();
        let mut query = world.query::<(Entity, &TrafficCar, &crate::traffic::Realm)>();
        let traffic: Vec<_> = (query.iter(world))
            .filter(|(.., realm)| realm.0 != 0)
            .map(|(entity, car, _)| (entity, car.body.position))
            .collect();
        most = most.max(traffic.len());
        let mut peers = world.query::<&server::Peer>();
        for (id, ran) in ids.iter().zip(&mut ran) {
            let Some(peer) = peers.iter(world).find(|peer| peer.id == *id) else {
                continue;
            };
            let car = peer.shadow.latest().unwrap();
            let at = car.body.position;
            let near = |far: f32| {
                traffic
                    .iter()
                    .filter(move |(_, there)| there.distance(at) < far)
            };
            met.extend(near(MEET).map(|(entity, _)| (*id, *entity)));
            let running = car.drivetrain.running;
            assert!(
                running || !*ran || near(BY).next().is_none(),
                "{id:?} drove into the traffic at {at:.0} after {} s",
                frames / 60
            );
            *ran = running;
        }
    }
    println!("{} s: {most} cars, met {}", frames / 60, met.len());
    assert!(most > 5, "only {most} cars about");
    assert!(met.len() > 2, "only {} met", met.len());
}
