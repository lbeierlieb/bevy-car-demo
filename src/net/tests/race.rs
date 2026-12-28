//! Races, AI drivers and time trials.

use super::*;

/// A race event at the origin, with a square loop 400 m a side around it: its
/// checkpoints in the middle of each side (the first on the north side, going east),
/// two grid spots just before the first, a barrier across a side road off its north side.
fn race_event() -> crate::events::Event {
    use crate::events::race::{Barrier, GridSpot, Route};
    let line = vec![
        Vec2::new(0.0, -200.0),
        Vec2::new(200.0, -200.0),
        Vec2::new(200.0, 0.0),
        Vec2::new(200.0, 200.0),
        Vec2::new(0.0, 200.0),
        Vec2::new(-200.0, 200.0),
        Vec2::new(-200.0, 0.0),
        Vec2::new(-200.0, -200.0),
        Vec2::new(0.0, -200.0),
    ];
    let spot = |x: f32, z: f32| GridSpot {
        at: Vec2::new(x, z),
        heading: 90.0,
    };
    crate::events::Event {
        kind: crate::events::EventKind::Race,
        look: crate::events::EventKind::Race.look(),
        name: "Races".into(),
        at: Vec2::ZERO,
        heading: 0.0,
        routes: vec![Route {
            name: "Square".into(),
            looped: true,
            grid: vec![spot(-10.0, -198.5), spot(-16.0, -201.5)],
            checkpoints: vec![line[0], line[2], line[4], line[6]],
            widths: vec![6.0; line.len()],
            marks: vec![0, 2, 4, 6, 8],
            barriers: vec![Barrier {
                at: Vec2::new(100.0, -210.0),
                out: Vec2::NEG_Y,
                width: 5.0,
            }],
            placed: Vec::new(),
            open: Vec::new(),
            line,
        }],
        start: None,
        strip: None,
        area: None,
        starts: Vec::new(),
    }
}

fn race_server(listener: &LoopbackListener) -> App {
    let mut server = server(listener);
    (server.world_mut().resource_mut::<Server>()).set_events(vec![race_event()]);
    server
}

/// A player's game with the events' lobby and the race at the origin.
fn racer(listener: &LoopbackListener, name: &str, x: f32) -> App {
    use crate::car::Held;
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    let mut app = player(listener, name, x);
    app.add_plugins(LobbyPlugin)
        .init_resource::<Held>()
        .insert_resource(choosing())
        .insert_resource(Events {
            list: vec![Placed {
                event: race_event().listed(),
                marker: Vec2::ZERO,
            }],
        });
    app
}

/// Drives a player's car (by hand) along the course from `from` to `to` metres, a few
/// frames every 8 m (as high over the ground as it was), everyone's games running.
fn drive_along(
    all: &mut [&mut App],
    who: usize,
    course: &crate::events::race::Course,
    from: f32,
    to: f32,
) {
    let mut s = from;
    while s < to {
        s = (s + 8.0).min(to);
        let (p, forward, _) = course.point(s % course.length());
        // (As high over the ground there as it is where it is.)
        let here = car(all[who]).body.position.xz();
        let terrain = all[who].world().resource::<Terrain>();
        let ground = |at: Vec2| terrain.ground(at.x, at.y, f32::INFINITY).height;
        let rise = ground(p) - ground(here);
        teleport(all[who], move |car| {
            car.body.position = Vec3::new(p.x, car.body.position.y + rise, p.y);
            car.body.velocity = Vec3::new(forward.x, 0.0, forward.y) * 20.0;
        });
        run(all, 3);
    }
}

/// A race: into the lobby, the host's settings and start; everyone on the grid, held
/// for the countdown, the others ghosts without contact, R to the last gate; the gates
/// in order (one cut doesn't count), the finish; the results once the last racer is
/// through or gone.
#[test]
fn a_race_runs_from_the_grid_to_the_results() {
    use crate::car::{Held, ResetRule};
    use crate::events::race::{COUNTDOWN, Course, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::events::view::{Act, RowKind};
    let listener = LoopbackListener::default();
    let mut server = race_server(&listener);
    let mut anna = racer(&listener, "Anna", 0.0);
    let mut ben = racer(&listener, "Ben", 3.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    // Stopped on the marker, asked what to do (the server's question): race.
    let asked = menu(all[1]).expect("asked on the marker");
    assert_eq!(asked.title, "Races");
    assert!(round(all[1]).is_none());
    press(all[1], "Race");
    run(&mut all, 5);
    press(all[2], "Race");
    run(&mut all, 5);
    let lobby = round(all[2]).expect("Ben is in the lobby");
    assert_eq!(lobby.players.len(), 2);
    assert!(matches!(lobby.game, Game::Race(_)));
    assert!(
        row(all[2], "Start the race").is_none(),
        "only the host starts it"
    );
    let settings = Settings {
        laps: 1,
        collisions: false,
        ..Settings::default()
    };
    // The host's settings through the lobby's rows, shown at once.
    menu_act(all[1], "Laps", Act::Slide(1.0));
    menu_act(all[1], "Cars collide", Act::Toggle(false));
    let shown = connection(all[1]).acks.shown(&menu(all[1]).unwrap());
    let laps = shown
        .rows
        .iter()
        .find(|r| r.id == row(all[1], "Laps").unwrap().id);
    assert!(matches!(
        laps.unwrap().kind,
        RowKind::Slider { value: 1.0, .. }
    ));
    run(&mut all, 5);
    assert_eq!(round(all[1]).unwrap().game, Game::Race(settings.clone()));
    act(all[2], Action::Start);
    press(all[1], "Start the race");
    run(&mut all, 10);
    let running = round(all[2]).unwrap();
    assert!(running.running(), "Anna, the host, started it");
    assert_eq!(running.game, Game::Race(settings));
    let Phase::Running { start, .. } = running.phase else {
        unreachable!()
    };
    // On the grid, held, the others ghosts, R to the grid.
    let course = Course::new(&race_event().routes[0], 1);
    for (i, slot) in [(1, 0), (2, 1)] {
        let p = car(all[i]).body.position.xz();
        let (spot, _) = course.grid(slot);
        assert!(p.distance(spot) < 0.5, "{p} isn't at {spot}");
        assert!(
            all[i].world().resource::<Held>().0,
            "held for the countdown"
        );
        assert!(!car(all[i]).parking_brake, "free to go at the green light");
        assert!(all[i].world().resource::<GhostPlayers>().0);
        let rules = &connection(all[i]).view.as_ref().unwrap().rules;
        assert!(rules.ghost_players && rules.private, "{rules:?}");
        assert_eq!(rules.held_until.map(|t| t.at), Some(start + COUNTDOWN));
        assert_eq!(rules.leave.as_deref(), Some("Leave the race"));
        assert!(matches!(rule(all[0], all[i]), ResetRule::Spot(..)));
        assert!(
            has_barriers(all[0], all[i]),
            "the server's car among the barriers"
        );
        assert!(
            all[i]
                .world()
                .resource::<crate::sim::Barriers>()
                .0
                .is_some(),
            "our car among them too"
        );
    }
    run(&mut all, (COUNTDOWN / FRAME) as usize + 10);
    assert!(!all[1].world().resource::<Held>().0, "go");
    // Anna drives through the first gates, then cuts across past the next one: it
    // doesn't count until she goes back through it.
    let gates = &course.gates;
    drive_along(&mut all, 1, &course, 20.0, gates[1].s + 5.0);
    let passed = |app: &App| round(app).unwrap().standing().unwrap().racers[0].gates;
    assert_eq!(passed(all[2]), 2);
    // Anna's gates as the server shows them: the third lit, the one after white, the
    // finish yellow (gates passed left out); Ben, on none, still sees the first three.
    // The route's barriers too.
    {
        use crate::events::race::shown::{FINISH_GATE, GATE_IDS, LATER_GATE, NEXT_GATE};
        use crate::events::view::ObjectKind;
        run(&mut all, 2);
        let gates = |app: &App| {
            let view = connection(app).view.clone().expect("a view");
            let barriers = (view.objects.iter())
                .filter(|o| matches!(o.kind, ObjectKind::Barrier { .. }))
                .count();
            assert_eq!(barriers, course.barriers.len());
            (view.objects.iter())
                .filter_map(|object| match object.kind {
                    ObjectKind::Gate { color, .. } => Some((object.id - GATE_IDS, color)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(gates(all[1]), [(2, NEXT_GATE), (3, FINISH_GATE)]);
        assert_eq!(
            gates(all[2]),
            [(0, NEXT_GATE), (1, LATER_GATE), (2, LATER_GATE)]
        );
    }
    drive_along(&mut all, 1, &course, gates[2].s + 20.0, gates[3].s + 5.0);
    assert_eq!(passed(all[2]), 2, "gate 3 was skipped");
    drive_along(
        &mut all,
        1,
        &course,
        gates[2].s - 10.0,
        course.length() + 5.0,
    );
    let standing = round(all[2]).unwrap().standing().unwrap().clone();
    let anna = &standing.racers[0];
    assert_eq!(usize::from(anna.gates), gates.len());
    assert!(anna.finished.is_some(), "through");
    assert_eq!(anna.laps.len(), 1);
    assert!(standing.closes.is_some(), "the others have a minute");
    // Ben leaves: the race is over, Anna first.
    act(all[2], Action::Leave);
    run(&mut all, 10);
    assert_eq!(round(all[2]), None);
    // Anna back by the marker (the server puts her there), in its lobby once stopped.
    run(&mut all, 90);
    let after = round(all[1]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Race(results)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(results.entries[0].name, "Anna");
    assert!(results.entries[0].time.is_some());
    assert_eq!(results.entries[1].name, "Ben");
    assert!(results.entries[1].left);
    assert!(
        after.best.is_empty(),
        "races don't make the time trials' list"
    );
    assert_eq!(rule(all[0], all[1]), ResetRule::Road);
    assert!(!all[1].world().resource::<GhostPlayers>().0);
    let rules = &connection(all[1]).view.as_ref().unwrap().rules;
    assert!(!rules.ghost_players && !rules.private && rules.held_until.is_none());
    assert!(!has_barriers(all[0], all[1]));
    assert!(
        all[1]
            .world()
            .resource::<crate::sim::Barriers>()
            .0
            .is_none()
    );
}

/// Whether the server's car of `player` runs into a race's barriers.
fn has_barriers(server: &App, player: &App) -> bool {
    let name = connection(player).name.clone();
    let world = server.world();
    let mut peers = world.try_query::<&crate::net::server::Peer>().unwrap();
    (peers.iter(world))
        .find(|peer| peer.name.as_deref() == Some(name.as_str()))
        .map(|peer| peer.shadow.barriers.is_some())
        .expect("the player on the server")
}

/// The race's settings in the lobby a player is in.
fn race_settings(app: &App) -> crate::events::race::Settings {
    round(app).unwrap().game.race().unwrap().clone()
}

/// A race with AI drivers on the `RING` test route through Baunach: Anna alone in the
/// lobby adds two in different cars (more than the grid has room for are refused), and
/// starts; they're players of the server's own, on the grid behind her, held for the
/// countdown, in her round's world, and drive round; the race is over a minute after
/// the first one's through, with their times in the results (marked as AI), and they're
/// gone.
/// The start of the Wasserhäusle Hillclimb (`events::LIST`, its first seven
/// checkpoints) as a sprint with three grid spots: a race's run needs no longer route.
const CLIMB: &str = "race -62 2280 0 Races\nroute sprint Short climb\n  \
    grid -2476.7 -2406.7 89\n  grid -2482.6 -2409.6 86\n  grid -2487.9 -2405.8 80\n  \
    -2465.9 -2414.3\n  -2469.2 -2501.4\n  -2516.5 -2572.0\n  -2578.9 -2523.4\n  \
    -2653.4 -2500.0\n  -2760.2 -2493.1\n  -2843.8 -2520.4\n";

#[test]
fn ai_drivers_race_from_the_grid_to_the_results() {
    use crate::events::race::{AiDriver, COUNTDOWN, Course, FINISH_GRACE, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    let terrain = Terrain::baked();
    let mut events = crate::events::parse(CLIMB).unwrap();
    crate::events::resolve(&mut events, &terrain).unwrap();
    let marker = events[0].at;
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    let mut with = Server::new(listener.clone()).with_spawn(Spawn {
        at: marker,
        heading: None,
    });
    with.trust_placements = true;
    with.set_events(events.clone());
    server.add_plugins(ServerPlugin).insert_resource(with);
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
    let mut all = [&mut server, &mut anna];
    run(&mut all, 20);
    // The route's racing line was built as the events came on the map.
    let lines = all[0].world().resource::<crate::events::rounds::Lines>();
    assert!(lines.get(0, 0).is_some(), "the racing line built");
    act(all[1], Action::Lobby(0));
    run(&mut all, 5);
    // Three AI drivers asked for: the grid has room for two besides Anna.
    let (vireo, merrow) = (trim("vireo.1-6"), trim("merrow.r80"));
    let settings = Settings {
        laps: 1,
        collisions: false,
        ai: vec![
            AiDriver { trim: merrow },
            AiDriver { trim: vireo },
            AiDriver { trim: vireo },
        ],
        ai_skill: 2,
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Race(settings)));
    run(&mut all, 5);
    let lobby = race_settings(all[1]);
    assert_eq!(
        lobby.ai,
        [AiDriver { trim: merrow }, AiDriver { trim: vireo }]
    );
    assert!(
        !round(all[1]).unwrap().preparing,
        "stock engines' maps are there"
    );
    act(all[1], Action::Start);
    run(&mut all, 10);
    let running = round(all[1]).unwrap();
    assert!(running.running(), "one player and AI drivers race");
    let ids = bots(all[0]);
    assert_eq!(ids.len(), 2);
    assert_eq!(
        &running.players[1..],
        &ids[..],
        "the AI drivers after the players"
    );
    let standing = running.standing().unwrap();
    let names: Vec<(&str, bool)> = (standing.racers.iter())
        .map(|r| (r.name.as_str(), r.ai))
        .collect();
    let (first, second) = (crate::events::ai::name(0), crate::events::ai::name(1));
    assert_eq!(names, [("Anna", false), (&*first, true), (&*second, true)]);
    // Not among the players anyone's told of.
    assert!(
        ids.iter()
            .all(|id| !connection(all[1]).players.contains_key(id))
    );
    // Listed as AI players, named so on the map.
    let listed: Vec<(protocol::PlayerId, String)> = (connection(all[1]).bots.iter())
        .map(|(id, name)| (*id, name.clone()))
        .collect();
    assert_eq!(listed, [(ids[0], first.clone()), (ids[1], second.clone())]);
    // Their cars show their names, marked.
    let mut tags: Vec<String> = remote(all[1]).into_iter().filter_map(|c| c.3).collect();
    tags.sort();
    assert_eq!(tags, [format!("{first} (AI)"), format!("{second} (AI)")]);
    // On the grid behind her, held, in her round's world.
    let course = Course::new(&events[0].routes[0], 1);
    let anna_realm = {
        let world = all[0].world_mut();
        (world.query::<(&server::Peer, Option<&crate::traffic::Realm>)>())
            .iter(world)
            .map(|(peer, realm)| (peer.id, realm.copied()))
            .collect::<std::collections::HashMap<_, _>>()
    };
    let anna_id = running.players[0];
    assert!(anna_realm[&anna_id].is_some());
    for (slot, id) in ids.iter().enumerate() {
        assert_eq!(anna_realm[id], anna_realm[&anna_id]);
        let world = all[0].world_mut();
        let mut peers = world.query::<&server::Peer>();
        let peer = peers.iter(world).find(|p| p.id == *id).unwrap();
        let car = peer.shadow.latest().expect("its car is there");
        let (spot, _) = course.grid(slot + 1);
        let p = car.body.position.xz();
        assert!(p.distance(spot) < 0.5, "{p} isn't at {spot}");
        assert!(car.hold > 0.0, "held for the countdown");
    }
    // Round they go (Anna stays on the grid); the results a minute after the first
    // one's through.
    let most = ((COUNTDOWN + 60.0 + FINISH_GRACE) / FRAME) as usize;
    let mut frames = (COUNTDOWN / FRAME) as usize + 120;
    run(&mut all, frames);
    let results = loop {
        run(&mut all, 60);
        frames += 60;
        if let Some(Phase::Lobby {
            last: Some(Outcome::Race(results)),
        }) = round(all[1]).map(|r| r.phase)
        {
            break results;
        }
        assert!(frames < most, "not over in {most} frames");
    };
    println!("{results:?}");
    let entries: Vec<(&str, bool, bool)> = (results.entries.iter())
        .map(|e| (e.name.as_str(), e.ai, e.time.is_some()))
        .collect();
    // The roadster first.
    assert_eq!(
        entries,
        [
            (&*first, true, true),
            (&*second, true, true),
            ("Anna", false, false)
        ]
    );
    for entry in &results.entries[..2] {
        let time = entry.time.unwrap();
        assert!((25.0..60.0).contains(&time), "{entry:?}");
    }
    run(&mut all, 5);
    assert!(bots(all[0]).is_empty(), "gone with the race");
    assert!(connection(all[1]).bots.is_empty(), "no longer listed");
    assert_eq!(round(all[1]).unwrap().players, [anna_id]);
}

/// The `RING` test route through Baunach with a full grid of `spots` (pole where
/// the route's is, the rest in single file behind it every 7.5 m: the road is 5 m
/// wide there): each on the road, facing along it, apart from the others.
fn ring_with_grid(terrain: &Terrain, spots: usize) -> crate::events::Event {
    use crate::events::race::{Course, GridSpot, order_grid};
    let mut events = crate::events::parse(crate::events::tests::RING).unwrap();
    crate::events::resolve(&mut events, terrain).unwrap();
    let mut event = events.remove(0);
    let route = &mut event.routes[0];
    let course = Course::new(route, 1);
    let length = course.length();
    let (pole, ..) = course.nearest(route.grid[0].at, 0.0, length).unwrap();
    route.grid = (0..spots)
        .map(|i| {
            let (at, forward, _) = course.point((pole - 7.5 * i as f32).rem_euclid(length));
            GridSpot {
                at,
                heading: GridSpot::heading_of(forward),
            }
        })
        .collect();
    order_grid(&mut route.grid, route.checkpoints[0]);
    for (i, spot) in route.grid.iter().enumerate() {
        let (on, along, width) = terrain.paved_road_near(spot.at).unwrap();
        assert!(
            on.distance(spot.at) < width / 2.0 - 1.0,
            "{spot:?} in {width} m"
        );
        assert!(
            along.dot(spot.forward()).abs() > 0.99,
            "{spot:?} along {along}"
        );
        for other in &route.grid[..i] {
            assert!(other.at.distance(spot.at) > 3.5, "{spot:?} by {other:?}");
        }
    }
    event
}

/// What a server step costs with full grids racing: `lobbies` races on the `RING`
/// test route (the map's houses and trees there, cars colliding, traffic as asked:
/// only without AI drivers), each with `humans` players (parked by the marker) and `ai`
/// AI drivers in a mix of the catalogue's trims, measured over `seconds` from the green
/// light: µs a step for the cars' steps, their collisions, the AI drivers' thinking and
/// the traffic, and for the whole server frame (sending, the rounds, the traffic coming
/// and going too).
fn grid_cost(lobbies: usize, humans: usize, ai: usize, traffic: bool, seconds: f64) -> String {
    use crate::events::race::{AiDriver, COUNTDOWN, Settings};
    use crate::events::round::{Action, Game};
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    let terrain = Terrain::baked();
    let ring = ring_with_grid(&terrain, 16);
    let marker = ring.at;
    let events: Vec<_> = (0..lobbies)
        .map(|i| crate::events::Event {
            name: format!("Ring {i}"),
            ..ring.clone()
        })
        .collect();
    let listener = LoopbackListener::default();
    let mut server = app_on(terrain);
    let mut with = Server::new(listener.clone()).with_spawn(Spawn {
        at: marker,
        heading: None,
    });
    with.trust_placements = true;
    with.set_events(events.clone());
    server.add_plugins(ServerPlugin).insert_resource(with);
    if traffic {
        server.add_plugins(crate::traffic::TrafficPlugin);
    }
    let mut players: Vec<App> = (0..lobbies * humans)
        .map(|i| {
            let name = format!("P{}-{}", i / humans, i % humans);
            let mut app = player_on(&listener, &name, marker, Terrain::baked());
            app.add_plugins(LobbyPlugin)
                .init_resource::<crate::car::Held>()
                .insert_resource(choosing())
                .insert_resource(Events {
                    list: (events.iter())
                        .map(|event| Placed {
                            event: event.listed(),
                            marker,
                        })
                        .collect(),
                });
            app
        })
        .collect();
    let trims = crate::catalogue::builtin().trims.len();
    let settings = Settings {
        laps: 3,
        traffic,
        collisions: true,
        ai: (0..ai)
            .map(|i| AiDriver {
                trim: (i % trims) as u16,
            })
            .collect(),
        ai_skill: 1,
        ..Settings::default()
    };
    let mut all: Vec<&mut App> = std::iter::once(&mut server)
        .chain(players.iter_mut())
        .collect();
    run(&mut all, 20);
    // The hosts first, then the others.
    for first in [true, false] {
        for (i, player) in all[1..].iter_mut().enumerate() {
            if (i % humans == 0) == first {
                act(player, Action::Lobby((i / humans) as u16));
            }
        }
        run(&mut all, 5);
    }
    // (Only the hosts' settings and starts are taken.)
    for player in &mut all[1..] {
        act(player, Action::Game(Game::Race(settings.clone())));
    }
    run(&mut all, 5);
    let mut waited = 0;
    while all[1..].iter().any(|p| round(p).unwrap().preparing) {
        run(&mut all, 10);
        waited += 10;
        assert!(waited < 3000, "the cars weren't prepared");
    }
    for player in &mut all[1..] {
        assert_eq!(race_settings(player).ai.len(), ai);
        assert_eq!(race_settings(player).traffic, traffic);
        act(player, Action::Start);
    }
    run(&mut all, 10);
    for player in &mut all[1..] {
        assert!(round(player).unwrap().running());
        // Parked by the marker, off the course.
        teleport(player, move |car| {
            *car = Car::spawn_at(
                car.setup.clone(),
                &Terrain::baked(),
                marker.x,
                marker.y,
                0.0,
            )
        });
    }
    assert_eq!(bots(all[0]).len(), lobbies * ai);
    run(&mut all, (COUNTDOWN / FRAME) as usize);
    all[0].world_mut().resource_mut::<server::Load>().all = Default::default();
    let mut frame = Duration::ZERO;
    for _ in 0..(seconds / FRAME) as usize {
        let started = std::time::Instant::now();
        all[0].update();
        frame += started.elapsed();
        for player in &mut all[1..] {
            player.update();
        }
    }
    let load = all[0].world().resource::<server::Load>().all.clone();
    let steps = f64::from(load.steps.max(1));
    let whole = frame.as_secs_f64() * 1e6 / steps;
    format!(
        "{lobbies} × ({humans} + {ai:2} AI) {:<11} | {:5.0} ({:4.1} cars) | {:4.0} | {:4.0} | \
         {:4.0} ({:3.0} cars) | {:5.0} | {whole:5.0} ({:2.0} %)",
        if traffic { "traffic" } else { "no traffic" },
        load.per_step(load.cars),
        f64::from(load.car_steps) / steps,
        load.per_step(load.collisions),
        load.per_step(load.think),
        load.per_step(load.traffic),
        f64::from(load.traffic_steps) / steps,
        load.total(),
        whole * 1e-6 * crate::sim::CHASSIS_HZ * 100.0,
    )
}

/// What a server step costs with full grids racing (printed; `GRID_SECONDS` each, 60
/// by default): one player and 15 AI drivers on a race, the server's default limit of
/// AI drivers (24) over two races, and traffic in a race of two players (a race with AI
/// drivers has none).
#[test]
#[ignore]
fn a_full_grid_costs() {
    let seconds = (std::env::var("GRID_SECONDS").ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(60.0);
    let lines = [
        grid_cost(1, 1, 15, false, seconds),
        grid_cost(2, 1, 12, false, seconds),
        grid_cost(1, 2, 0, true, seconds),
    ];
    println!(
        "µs a server step:\nraces                         | car steps        | \
         collisions | think | traffic      | sum   | whole frame (of the thread)"
    );
    for line in lines {
        println!("{line}");
    }
}

/// AI drivers in race lobbies: no more than the grid has spots for besides the players,
/// nor than the server takes for all races (`--ai-cars`), counting only those racing (a
/// lobby's are taken up at its start, which is refused while other races have them);
/// a player joining a full lobby takes the last one's spot; only players count as
/// host; a race of AI drivers alone ends.
#[test]
fn ai_drivers_are_limited_by_the_grid_and_the_server() {
    use crate::events::race::{AiDriver, Settings};
    use crate::events::round::{Action, Game};
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    // Two races: the square with four spots, another one far off.
    let mut square = race_event();
    let spot = |x: f32, z: f32| crate::events::race::GridSpot {
        at: Vec2::new(x, z),
        heading: 90.0,
    };
    square.routes[0]
        .grid
        .extend([spot(-22.0, -198.5), spot(-28.0, -201.5)]);
    let mut far = square.clone();
    far.at = Vec2::new(1000.0, 0.0);
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    let events = vec![square.clone(), far.clone()];
    server.insert_resource(with.with_events(events.clone()).with_ai_cars(3));
    let racer = |name: &str, x: f32| {
        let mut app = player(&listener, name, x);
        app.add_plugins(LobbyPlugin)
            .init_resource::<crate::car::Held>()
            .insert_resource(choosing())
            .insert_resource(Events {
                list: (events.iter())
                    .map(|event| Placed {
                        event: event.listed(),
                        marker: event.at,
                    })
                    .collect(),
            });
        app
    };
    let mut anna = racer("Anna", 0.0);
    let mut ben = racer("Ben", 3.0);
    let mut cleo = racer("Cleo", 1000.0);
    let mut all = [&mut server, &mut anna, &mut ben, &mut cleo];
    run(&mut all, 20);
    act(all[1], Action::Lobby(0));
    act(all[3], Action::Lobby(1));
    run(&mut all, 5);
    let five = Settings {
        ai: vec![AiDriver { trim: 0 }; 5],
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Race(five.clone())));
    run(&mut all, 5);
    assert_eq!(race_settings(all[1]).ai.len(), 3, "four spots, one player");
    let lobby = round(all[1]).unwrap();
    assert_eq!(lobby.ai_room, 3, "the server takes three");
    // Cleo's lobby gets three as well: Anna's aren't racing.
    act(all[3], Action::Game(Game::Race(five.clone())));
    run(&mut all, 5);
    assert_eq!(race_settings(all[3]).ai.len(), 3);
    assert_eq!(round(all[3]).unwrap().ai_room, 3);
    // Ben joins Anna's full lobby: he takes the last AI driver's spot.
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    assert_eq!(round(all[2]).unwrap().players.len(), 2);
    assert_eq!(race_settings(all[1]).ai.len(), 2);
    // A trim the catalogue hasn't got is the start car.
    let mut odd = race_settings(all[1]);
    odd.ai[1].trim = 999;
    act(all[1], Action::Game(Game::Race(odd)));
    run(&mut all, 5);
    let start = crate::events::ai::start_trim(&crate::catalogue::builtin());
    assert_eq!(race_settings(all[1]).ai[1].trim, start);
    // Anna starts: two AI drivers spawned, nobody told of them as players.
    act(all[1], Action::Start);
    run(&mut all, 10);
    let running = round(all[2]).unwrap();
    assert!(running.running());
    assert_eq!(running.players.len(), 4);
    assert_eq!(bots(all[0]).len(), 2);
    assert_eq!(connection(all[2]).players.len(), 2, "Anna and Cleo");
    // Cleo's three are more than the server takes now: she's told (the window shows
    // why), and her start is refused.
    let lobby = round(all[3]).unwrap();
    assert_eq!(lobby.ai_room, 1, "two of three racing");
    assert!(lobby.game.race().unwrap().ai.len() > usize::from(lobby.ai_room));
    act(all[3], Action::Start);
    run(&mut all, 10);
    assert!(!round(all[3]).unwrap().running(), "refused");
    assert_eq!(bots(all[0]).len(), 2);
    // Anna leaves: Ben hosts, not an AI driver; Ben leaves: AI drivers alone, it's
    // over, and they're gone.
    act(all[1], Action::Leave);
    run(&mut all, 5);
    let running = round(all[2]).unwrap();
    assert!(running.running());
    assert_eq!(running.host, running.players[0]);
    act(all[2], Action::Leave);
    run(&mut all, 5);
    assert!(bots(all[0]).is_empty());
    let rounds = all[0].world().resource::<crate::events::rounds::Rounds>();
    assert_eq!(rounds.iter().count(), 1, "only Cleo's lobby is left");
    // Now Cleo's three can race.
    assert_eq!(round(all[3]).unwrap().ai_room, 3);
    act(all[3], Action::Start);
    run(&mut all, 10);
    assert!(round(all[3]).unwrap().running());
    assert_eq!(bots(all[0]).len(), 3);
}

/// AI drivers and traffic are either-or in a race: settings with both lose the traffic
/// (the AI drivers stay); without AI drivers traffic can be on again; a lobby with AI
/// drivers starts with no traffic in its world.
#[test]
fn a_race_has_ai_drivers_or_traffic() {
    use crate::events::race::{AiDriver, Settings};
    use crate::events::round::{Action, Game};
    use crate::traffic::{Realm, Traffic};
    let listener = LoopbackListener::default();
    let mut server = race_server(&listener);
    let mut anna = racer(&listener, "Anna", 0.0);
    let mut all = [&mut server, &mut anna];
    run(&mut all, 20);
    act(all[1], Action::Lobby(0));
    run(&mut all, 5);
    let both = Settings {
        laps: 1,
        traffic: true,
        ai: vec![AiDriver { trim: 0 }],
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Race(both.clone())));
    run(&mut all, 5);
    let lobby = race_settings(all[1]);
    assert!(!lobby.traffic, "the AI drivers win");
    assert_eq!(lobby.ai.len(), 1);
    // The last AI driver removed: traffic can be on.
    let traffic = Settings {
        ai: Vec::new(),
        ..both.clone()
    };
    act(all[1], Action::Game(Game::Race(traffic)));
    run(&mut all, 5);
    let lobby = race_settings(all[1]);
    assert!(lobby.traffic && lobby.ai.is_empty());
    // An AI driver again, traffic still asked for: off, and so it starts.
    act(all[1], Action::Game(Game::Race(both)));
    run(&mut all, 5);
    assert!(!race_settings(all[1]).traffic);
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    let anna_id = round(all[1]).unwrap().players[0];
    let realm = {
        let world = all[0].world_mut();
        (world.query::<(&server::Peer, Option<&Realm>)>())
            .iter(world)
            .find(|(peer, _)| peer.id == anna_id)
            .map(|(_, realm)| Realm::of(realm))
            .unwrap()
    };
    assert_ne!(realm, Realm::NORMAL);
    let traffic = all[0].world().resource::<Traffic>();
    assert_eq!(
        traffic.realms.get(&realm),
        Some(&0),
        "no traffic in its world"
    );
}

/// A race on one trim for everyone: the players are lent a stock car of it at the
/// start (full, the server's the same; the AI driver keeps its own trim), and each has
/// their own car back as it was once it's over for them: Ben leaving mid-race, Anna
/// when the race ends.
#[test]
fn a_race_on_a_set_trim_lends_it_and_gives_the_own_cars_back() {
    use crate::events::race::{AiDriver, Cars, Course, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    use crate::spec::CarSpec;
    let mut square = race_event();
    square.routes[0].grid.push(crate::events::race::GridSpot {
        at: Vec2::new(-22.0, -198.5),
        heading: 90.0,
    });
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(vec![square.clone()]);
    let racer = |name: &str, x: f32| {
        let mut app = player(&listener, name, x);
        app.add_plugins(LobbyPlugin)
            .init_resource::<crate::car::Held>()
            .insert_resource(choosing())
            .insert_resource(Events {
                list: vec![Placed {
                    event: square.listed(),
                    marker: Vec2::ZERO,
                }],
            });
        app
    };
    let mut anna = racer("Anna", 0.0);
    let mut ben = racer("Ben", 3.0);
    teleport(&mut anna, move |car| car.refuel(0.5));
    teleport(&mut ben, move |car| car.refuel(0.3));
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    act(all[1], Action::Lobby(0));
    run(&mut all, 5);
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    // Their own cars as they are.
    let own = |app: &mut App| {
        let car = car(app);
        (CarSpec::of(&car.setup), car.fuel.litres())
    };
    let (annas, bens) = (own(all[1]), own(all[2]));
    let catalogue = crate::catalogue::builtin();
    let (vireo, merrow) = (trim("vireo.1-6"), trim("merrow.r80"));
    let lent = CarSpec::of(&CarSetup::of_trim(&catalogue, "merrow.r80").unwrap());
    assert_ne!(annas.0, lent);
    let settings = Settings {
        laps: 1,
        collisions: false,
        cars: Cars::Trim(merrow),
        ai: vec![AiDriver { trim: vireo }],
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Race(settings.clone())));
    run(&mut all, 5);
    assert_eq!(race_settings(all[2]), settings, "Ben sees it");
    assert!(!round(all[1]).unwrap().preparing);
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    // Both lent the roadster, full; the AI driver in its Vireo.
    for i in [1, 2] {
        let car = car(all[i]);
        assert_eq!(CarSpec::of(&car.setup), lent, "lent");
        assert!(
            (car.fuel.litres() - car.setup.tank.litres).abs() < 0.01,
            "full"
        );
    }
    let on_server = |server: &mut App| {
        let world = server.world_mut();
        let mut peers = world.query::<&server::Peer>();
        (peers.iter(world))
            .map(|peer| {
                let car = peer.shadow.latest().map(|car| car.fuel.litres());
                (peer.bot.is_some(), peer.shadow.spec().cloned(), car)
            })
            .collect::<Vec<_>>()
    };
    // A player's car on the server: what it's built of, and its fuel.
    let servers = |server: &mut App, name: &str| {
        let world = server.world_mut();
        let mut peers = world.query::<&server::Peer>();
        let peer = (peers.iter(world))
            .find(|peer| peer.name.as_deref() == Some(name))
            .unwrap();
        let car = peer.shadow.latest().unwrap();
        (peer.shadow.spec().unwrap().clone(), car.fuel.litres())
    };
    let vireos = CarSpec::of(&CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap());
    let full = car(all[1]).setup.tank.litres;
    for (bot, spec, litres) in on_server(all[0]) {
        let want = if bot { &vireos } else { &lent };
        assert_eq!(spec.as_ref(), Some(want), "bot {bot}");
        if !bot {
            assert!((litres.unwrap() - full).abs() < 0.01, "lent full");
        }
    }
    // Off they go; Ben leaves mid-race: his own car back as it was.
    run(
        &mut all,
        (crate::events::race::COUNTDOWN / FRAME) as usize + 10,
    );
    let course = Course::new(&square.routes[0], 1);
    drive_along(&mut all, 2, &course, 20.0, 200.0);
    act(all[2], Action::Leave);
    run(&mut all, 10);
    assert_eq!(round(all[2]), None);
    assert!(round(all[1]).unwrap().running(), "Anna races on");
    let back = own(all[2]);
    assert_eq!(back.0, bens.0, "Ben's own car");
    assert!((back.1 - bens.1).abs() < 0.01, "as it was");
    let (spec, litres) = servers(all[0], "Ben");
    assert_eq!(spec, bens.0, "the server's the same");
    assert!((litres - bens.1).abs() < 0.01);
    assert!(CarSpec::of(&car(all[1]).setup) == lent, "Anna still lent");
    // Anna through the finish; the race over a minute later at the most (the AI
    // driver may finish first): her own car back as it was.
    drive_along(&mut all, 1, &course, 20.0, course.length() + 5.0);
    let mut frames = 0;
    loop {
        run(&mut all, 60);
        frames += 60;
        if let Some(Phase::Lobby {
            last: Some(Outcome::Race(_)),
        }) = round(all[1]).map(|r| r.phase)
        {
            break;
        }
        assert!(frames < 70 * 60, "not over");
    }
    run(&mut all, 10);
    let back = own(all[1]);
    assert_eq!(back.0, annas.0, "Anna's own car");
    assert!((back.1 - annas.1).abs() < 0.01, "as it was");
    assert_eq!(on_server(all[0]).len(), 2, "the AI driver's gone");
    let (spec, litres) = servers(all[0], "Anna");
    assert_eq!(spec, annas.0, "the server's the same");
    assert!((litres - annas.1).abs() < 0.01);
}

/// A time trial: a round of one nobody else joins; started again, then a lap that
/// goes on the best times.
#[test]
fn a_time_trial_puts_its_lap_on_the_best_times() {
    use crate::car::{Held, ResetRule};
    use crate::events::race::{COUNTDOWN, Course, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    let listener = LoopbackListener::default();
    let mut server = race_server(&listener);
    let mut anna = racer(&listener, "Anna", 0.0);
    let mut ben = racer(&listener, "Ben", 3.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    act(all[1], Action::Trial(0));
    run(&mut all, 5);
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    assert_eq!(
        round(all[1]).unwrap().players.len(),
        1,
        "a trial is private"
    );
    assert_eq!(
        round(all[2]).unwrap().players.len(),
        1,
        "Ben opened a race lobby"
    );
    let settings = Settings {
        laps: 1,
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Race(settings.clone())));
    act(all[1], Action::Start);
    run(&mut all, 10);
    let trial = round(all[1]).unwrap();
    assert!(trial.running(), "alone");
    assert_eq!(trial.game, Game::Trial(settings), "still a trial");
    assert_eq!(rule(all[0], all[1]), ResetRule::Never);
    run(&mut all, (COUNTDOWN / FRAME) as usize + 10);
    let course = Course::new(&race_event().routes[0], 1);
    drive_along(&mut all, 1, &course, 20.0, course.gates[2].s + 5.0);
    // Start again: back on the grid, held, nothing passed.
    act(all[1], Action::Restart);
    run(&mut all, 10);
    let p = car(all[1]).body.position.xz();
    assert!(p.distance(course.grid(0).0) < 0.5);
    assert!(all[1].world().resource::<Held>().0);
    assert_eq!(
        round(all[1]).unwrap().standing().unwrap().racers[0].gates,
        0
    );
    run(&mut all, (COUNTDOWN / FRAME) as usize + 10);
    // (To just past the finish: moving the car after the trial ends would leave its
    // lobby.)
    drive_along(&mut all, 1, &course, 20.0, course.length() + 3.0);
    run(&mut all, 5);
    let after = round(all[1]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Race(results)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    let time = results.entries[0].time.unwrap();
    assert_eq!(after.best.len(), 1);
    assert_eq!(after.best[0].name, "Anna");
    assert_eq!(
        after.best[0].car,
        crate::events::race::OWN_CAR,
        "in her own car"
    );
    assert!((after.best[0].time - time).abs() < 0.01);
    // Ben's lobby, on the same route, sees it too.
    assert_eq!(round(all[2]).unwrap().best, after.best);
}

/// A time trial in a lent car, as a race's: its lobby offers the catalogue's trims ("You
/// drive"), a trim the catalogue hasn't got is the start car's, and the start lends the
/// trim chosen, stock and full (the server's the same); started again, the lent car is
/// back on the grid, held, nothing passed, still the lent one; leaving gives the own car
/// back as it was.
#[test]
fn a_time_trial_on_a_set_trim_lends_it() {
    use crate::car::Held;
    use crate::events::race::{COUNTDOWN, Cars, Course, Settings};
    use crate::events::round::{Action, Game};
    use crate::spec::CarSpec;
    let listener = LoopbackListener::default();
    let mut server = race_server(&listener);
    let mut anna = racer(&listener, "Anna", 0.0);
    teleport(&mut anna, move |car| car.refuel(0.4));
    let mut all = [&mut server, &mut anna];
    run(&mut all, 20);
    act(all[1], Action::Trial(0));
    run(&mut all, 5);
    assert!(row(all[1], "You drive").is_some(), "the choice is offered");
    let own = |app: &mut App| {
        let car = car(app);
        (CarSpec::of(&car.setup), car.fuel.litres())
    };
    let annas = own(all[1]);
    let catalogue = crate::catalogue::builtin();
    // Not a trim of the catalogue's: the start car's.
    let unknown = Settings {
        cars: Cars::Trim(u16::MAX),
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Trial(unknown)));
    run(&mut all, 5);
    let start = crate::events::ai::start_trim(&catalogue);
    assert_eq!(race_settings(all[1]).cars, Cars::Trim(start));
    // The roadster.
    let settings = Settings {
        laps: 1,
        cars: Cars::Trim(trim("merrow.r80")),
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Trial(settings.clone())));
    run(&mut all, 5);
    assert_eq!(race_settings(all[1]), settings);
    assert!(!round(all[1]).unwrap().preparing);
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    let lent = CarSpec::of(&CarSetup::of_trim(&catalogue, "merrow.r80").unwrap());
    assert_ne!(annas.0, lent);
    let car = car(all[1]);
    assert_eq!(CarSpec::of(&car.setup), lent, "lent");
    assert!(
        (car.fuel.litres() - car.setup.tank.litres).abs() < 0.01,
        "full"
    );
    let on_server = |server: &mut App| {
        let world = server.world_mut();
        let mut peers = world.query::<&server::Peer>();
        let peer = peers.iter(world).next().unwrap();
        peer.shadow.spec().cloned().unwrap()
    };
    assert_eq!(on_server(all[0]), lent, "the server's the same");
    // Past a gate, then started again: the lent car back on the grid, held, nothing
    // passed.
    run(&mut all, (COUNTDOWN / FRAME) as usize + 10);
    let course = Course::new(&race_event().routes[0], 1);
    drive_along(&mut all, 1, &course, 20.0, course.gates[2].s + 5.0);
    let gates = |app: &mut App| round(app).unwrap().standing().unwrap().racers[0].gates;
    assert!(gates(all[1]) > 0, "a gate passed");
    act(all[1], Action::Restart);
    run(&mut all, 10);
    let (grid, yaw) = course.grid(0);
    let car = self::car(all[1]);
    let p = car.body.position.xz();
    assert!(p.distance(grid) < 0.5, "on the grid: {p} for {grid}");
    let off = (crate::car::heading(car.body.rotation) - yaw + std::f32::consts::PI)
        .rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    assert!(off.abs() < 3f32.to_radians(), "facing the course: {off}");
    // (Settling on its springs, it may still move up or down.)
    let speed = car.body.velocity.xz().length();
    assert!(speed < 0.5, "standing: {speed}");
    assert_eq!(CarSpec::of(&car.setup), lent, "still lent");
    assert!(all[1].world().resource::<Held>().0, "held");
    assert_eq!(gates(all[1]), 0, "nothing passed");
    assert_eq!(on_server(all[0]), lent, "the server's still lent");
    // Left: her own car back as it was.
    act(all[1], Action::Leave);
    run(&mut all, 10);
    let back = own(all[1]);
    assert_eq!(back.0, annas.0, "Anna's own car");
    assert!((back.1 - annas.1).abs() < 0.01, "as it was");
    assert_eq!(on_server(all[0]), annas.0);
}

/// The host orders the grid: the lobby's list of racers (players and AI drivers) is the
/// grid's order, by default the players as they came, then the AI drivers; another
/// player's move or shuffle is refused; the host's arrow moves a racer; a player coming
/// later is at the bottom; "Random" shuffles it; the host leaving hands the lobby to the
/// one who came first of the others, their order kept less the host; at the start
/// everyone stands on the grid spot of their place.
#[test]
fn the_host_orders_the_grid() {
    use crate::events::race::{AiDriver, Course, Entrant, Settings};
    use crate::events::round::{Action, Game};
    use crate::events::view::{Act, RowKind};
    let mut event = race_event();
    let spot = |x: f32, z: f32| crate::events::race::GridSpot {
        at: Vec2::new(x, z),
        heading: 90.0,
    };
    (event.routes[0].grid).extend([spot(-22.0, -198.5), spot(-28.0, -201.5)]);
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(vec![event.clone()]);
    let mut anna = racer(&listener, "Anna", 0.0);
    let mut ben = racer(&listener, "Ben", 3.0);
    let mut cleo = racer(&listener, "Cleo", 6.0);
    let mut all = [&mut server, &mut anna, &mut ben, &mut cleo];
    run(&mut all, 20);
    act(all[1], Action::Lobby(0));
    run(&mut all, 5);
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    let one = Settings {
        ai: vec![AiDriver { trim: 0 }],
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Race(one)));
    run(&mut all, 5);
    let (a, b) = match round(all[1]).unwrap().players[..] {
        [a, b] => (a, b),
        ref players => panic!("{players:?}"),
    };
    let order = |app: &App| {
        let round = round(app).unwrap();
        (round.game.race().unwrap()).grid_order(&round.players)
    };
    use Entrant::{Ai, Player};
    assert_eq!(order(all[1]), [Player(a), Player(b), Ai(0)], "by default");
    // Ben isn't the host: his arrow and shuffle are refused.
    let theirs = menu(all[2]).unwrap();
    let own = (theirs.rows.iter())
        .find(|row| matches!(&row.kind, RowKind::Info { label, .. } if label == "2. Ben (you)"))
        .expect("Ben's row, second");
    assert!(own.moves.is_none(), "no arrows for Ben");
    (all[2].world_mut().resource_mut::<Connection>()).menu_act(
        theirs.id,
        theirs.rev,
        own.id,
        Act::Up,
    );
    act(all[2], Action::Shuffle);
    run(&mut all, 5);
    assert_eq!(race_settings(all[1]).grid, None, "refused");
    // Anna moves Ben up to pole; Cleo comes and is at the bottom.
    menu_act(all[1], "2. Ben: let them set it", Act::Up);
    run(&mut all, 5);
    assert_eq!(order(all[2]), [Player(b), Player(a), Ai(0)]);
    act(all[3], Action::Lobby(0));
    run(&mut all, 5);
    let c = round(all[3]).unwrap().players[2];
    assert_eq!(order(all[3]), [Player(b), Player(a), Ai(0), Player(c)]);
    // Random: everyone still on it, once each.
    press(all[1], "Random grid order");
    run(&mut all, 5);
    assert!(race_settings(all[1]).grid.is_some(), "shuffled");
    let mut shuffled = order(all[1]);
    let key = |e: &Entrant| format!("{e:?}");
    shuffled.sort_by_key(key);
    let mut everyone = vec![Player(a), Player(b), Player(c), Ai(0)];
    everyone.sort_by_key(key);
    assert_eq!(shuffled, everyone);
    // Anna leaves: Ben, who came first of the others, hosts; the order stays less Anna.
    let before = order(all[2]);
    act(all[1], Action::Leave);
    run(&mut all, 5);
    let lobby = round(all[2]).unwrap();
    assert_eq!(lobby.host, b);
    let less: Vec<_> = (before.into_iter()).filter(|&e| e != Player(a)).collect();
    assert_eq!(order(all[2]), less);
    // Ben starts: each on the grid spot of their place.
    act(all[2], Action::Start);
    run(&mut all, 10);
    let running = round(all[2]).unwrap();
    assert!(running.running());
    let course = Course::new(&event.routes[0], 3);
    for (i, &entrant) in less.iter().enumerate() {
        assert_eq!(running.slot(running.grid[i]), i);
        match entrant {
            Player(p) => {
                assert_eq!(running.grid[i], p);
                let who = if p == b { 2 } else { 3 };
                let at = car(all[who]).body.position.xz();
                let (spot, _) = course.grid(i);
                assert!(at.distance(spot) < 0.5, "{at} isn't at {spot}");
            }
            Ai(_) => assert!(bots(all[0]).contains(&running.grid[i])),
        }
    }
}

/// The user's case: a server whose spawn is on REWE Baunach's parking lot, by the races'
/// marker, and a game whose shops' `arrive` writes `WantsGhost` before the lobby's, as in
/// the game. Into the race from the lot; Ben leaves it under way, Anna finishes and is
/// back in the lobby: both are put back on the lot (not in the road's lanes in front),
/// and over the seconds after, where each car is and whether it's a ghost (in its game
/// and on the server) settle and stay, the game's and the server's alike.
#[test]
fn leaving_a_race_by_a_parking_lot_puts_the_car_back_on_it_and_it_settles() {
    use crate::events::race::{Course, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    use crate::looks::Ghost;
    let terrain = Terrain::baked();
    let mut events = crate::events::parse(CLIMB).unwrap();
    crate::events::resolve(&mut events, &terrain).unwrap();
    events[0].at = Vec2::new(-73.0, 2290.0);
    let marker = events[0].at;
    let lot = terrain
        .lot_at(marker)
        .expect("the marker on the lot")
        .clone();
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    let mut with = Server::new(listener.clone()).with_spawn(Spawn {
        at: Vec2::new(-80.0, 2280.0),
        heading: None,
    });
    with.trust_placements = true;
    with.set_events(events.clone());
    server
        .add_plugins((ServerPlugin, crate::traffic::NetworkPlugin))
        .insert_resource(with);
    let racer = |name: &str, at: Vec2| {
        let mut app = player_on(&listener, name, at, Terrain::baked());
        app.add_plugins(LobbyPlugin)
            .init_resource::<crate::car::Held>()
            .init_resource::<crate::shops::Shops>()
            .init_resource::<crate::shops::AtShop>()
            .init_resource::<crate::menu::nav::MenuInput>()
            .add_systems(
                Update,
                crate::shops::arrive.in_set(crate::menu::nav::MenuSet::Windows),
            )
            .insert_resource(choosing())
            .insert_resource(Events {
                list: vec![Placed {
                    event: events[0].listed(),
                    marker,
                }],
            });
        app
    };
    let mut anna = racer("Anna", marker);
    let mut ben = racer("Ben", marker + Vec2::new(0.0, 5.0));
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    // Our car's `haunt` reads `WantsGhost` after every system that writes it (else the
    // game's threads run it before, between or after them, a different way each frame,
    // and the car flickers between a ghost and not).
    let racing = &*all[1];
    let update = racing.world().resource::<Schedules>().get(Update).unwrap();
    let wants = (racing.world().component_id::<crate::net::WantsGhost>()).unwrap();
    let names: std::collections::HashMap<_, _> = (update.systems().unwrap())
        .map(|(key, system)| (key, system.name().to_string()))
        .collect();
    let unordered: Vec<(&String, &String)> = (update.graph().conflicting_systems().iter())
        .filter(|(.., on)| on.contains(&wants))
        .map(|(a, b, _)| (&names[a], &names[b]))
        .collect();
    assert!(unordered.is_empty(), "{unordered:?}");
    act(all[1], Action::Lobby(0));
    run(&mut all, 5);
    act(all[2], Action::Lobby(0));
    run(&mut all, 5);
    assert_eq!(round(all[1]).unwrap().players.len(), 2, "in the lobby");
    let settings = Settings {
        laps: 1,
        collisions: false,
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Race(settings)));
    run(&mut all, 5);
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    run(
        &mut all,
        (crate::events::race::COUNTDOWN / FRAME) as usize + 10,
    );
    // Each frame for three seconds: where each car is, and whether it's a ghost, in
    // their game and on the server.
    let watch = |all: &mut [&mut App; 3], who: usize, name: &str| {
        let mut seen = Vec::new();
        for _ in 0..180 {
            run(all, 1);
            let ghost = (all[who]
                .world_mut()
                .query_filtered::<Has<Ghost>, With<Car>>())
            .single(all[who].world())
            .unwrap();
            let p = car(all[who]).body.position.xz();
            let world = all[0].world_mut();
            let on_server = (world.query::<&server::Peer>().iter(world))
                .find(|peer| peer.name.as_deref() == Some(name))
                .unwrap()
                .ghost;
            seen.push((p, ghost, on_server));
        }
        let (at, ..) = seen[0];
        assert!(
            lot.depth(at) >= crate::terrain::lots::LOT_IN,
            "{name}: {at} not on the lot"
        );
        let settled = seen[30];
        for &(p, ghost, on_server) in &seen[30..] {
            assert!(p.distance(at) < 0.5, "{name} moved from {at} to {p}");
            assert_eq!(
                (ghost, on_server),
                (settled.1, settled.2),
                "{name}: {seen:?}"
            );
        }
        settled
    };
    // Ben leaves under way: out of the event, no ghost.
    let course = Course::new(&events[0].routes[0], 1);
    drive_along(&mut all, 2, &course, 0.0, 100.0);
    act(all[2], Action::Leave);
    run(&mut all, 10);
    assert_eq!(round(all[2]), None);
    let (_, ghost, held) = watch(&mut all, 2, "Ben");
    assert!(!ghost && !held, "Ben's a ghost");
    // Anna through the finish: back in the lobby, a ghost there.
    // (A sprint: its end is the finish.)
    drive_along(&mut all, 1, &course, 0.0, course.length() - 0.1);
    run(&mut all, 10);
    assert!(
        matches!(
            round(all[1]).map(|r| r.phase),
            Some(Phase::Lobby {
                last: Some(Outcome::Race(_))
            })
        ),
        "the race not over: {:?}",
        round(all[1]).map(|r| r.phase)
    );
    let (_, ghost, held) = watch(&mut all, 1, "Anna");
    assert!(ghost && held, "Anna isn't a ghost in the lobby");
}

/// An event's round in a weather of its own: a time trial set (in its lobby's menu) to
/// heavy rain on a dry day. Under way, the driver's car is in the rain, the road soaked
/// from the start, on the server as in the game, and the game sees the round's weather
/// apart from the world's; a player in the normal world stays dry. Driving in it, the
/// prediction agrees with the server (no correction). Leaving, the car is back in the
/// world's weather; a round on "current weather" has the world's very timeline.
#[test]
fn a_round_in_fixed_rain_on_a_dry_day() {
    use crate::events::race::COUNTDOWN;
    use crate::events::round::Action;
    use crate::events::view::Act;
    use crate::weather::{Kind, Source, Timeline};
    let listener = LoopbackListener::default();
    let mut server = race_server(&listener);
    let dry = (server.world_mut().remove_resource::<Server>().unwrap())
        .with_weather(Source::Fixed(Kind::Clear));
    server.insert_resource(dry);
    let mut anna = racer(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 80.0);
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    let world = all[0].world().resource::<Server>().weather();
    assert_eq!(world.source, Source::Fixed(Kind::Clear));
    // The car's weather on the server, and in its game.
    let servers = |server: &mut App, name: &str| {
        let world = server.world_mut();
        let mut peers = world.query::<&server::Peer>();
        let peer = (peers.iter(world))
            .find(|peer| peer.name.as_deref() == Some(name))
            .unwrap();
        peer.shadow.latest().unwrap().climate.unwrap()
    };
    let climate = |app: &mut App| car(app).climate.unwrap();
    act(all[1], Action::Trial(0));
    run(&mut all, 5);
    // Chosen in the lobby's menu, as the car is: "Current weather", then the states.
    assert!(row(all[1], "Weather").is_some(), "the choice is offered");
    let heavy = 1 + Kind::ALL
        .iter()
        .position(|&k| k == Kind::HeavyRain)
        .unwrap();
    menu_act(all[1], "Weather", Act::Choose(heavy as u16));
    run(&mut all, 5);
    let settings = race_settings(all[1]);
    assert_eq!(settings.weather, Source::Fixed(Kind::HeavyRain));
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    let rain = Timeline {
        seed: world.seed,
        source: Source::Fixed(Kind::HeavyRain),
    };
    let (theirs, ours) = (servers(all[0], "Anna"), climate(all[1]));
    assert_eq!((theirs.timeline, ours.timeline), (rain, rain));
    let wet = ours.now().1;
    assert!(wet > 0.99, "soaked from the start: {wet}");
    let known = connection(all[1]).weather.unwrap();
    assert_eq!((known.timeline, known.here), (world, rain));
    assert_eq!(known.apart(), Some(Kind::HeavyRain));
    // Ben, in the normal world, dry.
    let bens = climate(all[2]);
    assert_eq!(bens.timeline, world);
    assert_eq!(bens.now().1, 0.0);
    assert_eq!(connection(all[2]).weather.unwrap().apart(), None);
    // Driving in the rain after the countdown (in first gear: it starts in neutral): the
    // prediction agrees with the server.
    let (corrected, _) = all[1]
        .world()
        .resource::<crate::net::predict::Prediction>()
        .corrections();
    run(&mut all, (COUNTDOWN / FRAME) as usize + 10);
    for frame in 0..600 {
        let t = frame as f32 * FRAME as f32;
        let mut wheel = all[1]
            .world_mut()
            .resource_mut::<crate::input::WheelInput>();
        wheel.shift_up = frame == 2;
        wheel.throttle = Some(if frame < 10 { 0.0 } else { 0.6 });
        wheel.steer = Some(0.1 * crate::maths::sin(t));
        run(&mut all, 1);
    }
    let prediction = all[1].world().resource::<crate::net::predict::Prediction>();
    let (now_corrected, compared) = prediction.corrections();
    println!("{now_corrected} of {compared} of the server's states corrected Anna's car");
    assert_eq!(now_corrected, corrected, "corrected in the rain");
    assert!(car(all[1]).fuel.distance > 20.0, "Anna drove off");
    // Left: back in the world's weather, on the server, in the game and in the look.
    {
        let mut wheel = all[1]
            .world_mut()
            .resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(0.0);
    }
    act(all[1], Action::Leave);
    run(&mut all, 10);
    assert_eq!(round(all[1]), None);
    let (theirs, ours) = (servers(all[0], "Anna"), climate(all[1]));
    assert_eq!((theirs.timeline, ours.timeline), (world, world));
    assert_eq!(ours.now().1, 0.0, "dry again");
    let known = connection(all[1]).weather.unwrap();
    assert_eq!((known.here, known.apart()), (world, None));
    // A round on the current weather: the world's very timeline.
    act(all[1], Action::Trial(0));
    run(&mut all, 5);
    assert_eq!(race_settings(all[1]).weather, Source::World);
    act(all[1], Action::Start);
    run(&mut all, 10);
    assert!(round(all[1]).unwrap().running());
    assert_eq!(climate(all[1]).timeline, world);
    assert_eq!(servers(all[0], "Anna").timeline, world);
    assert_eq!(connection(all[1]).weather.unwrap().apart(), None);
}
