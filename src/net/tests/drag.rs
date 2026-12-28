//! Drag races.

use super::*;

/// A drag strip on the flat ground: its marker at the origin, the start line 30 m
/// north of it, the strip 7 m wide and straight north.
fn drag_event() -> crate::events::Event {
    use crate::events::drag::{QUARTER, SHUTDOWN, Strip};
    let start = Vec2::new(0.0, -30.0);
    crate::events::Event {
        kind: crate::events::EventKind::Drag,
        look: crate::events::EventKind::Drag.look(),
        name: "Strip".into(),
        at: Vec2::ZERO,
        heading: 0.0,
        routes: Vec::new(),
        start: Some((start, 0.0)),
        strip: Some(Strip {
            line: vec![start, start - Vec2::Y * (QUARTER + SHUTDOWN)],
            width: 7.0,
        }),
        area: None,
        starts: Vec::new(),
    }
}

fn drag_strip() -> crate::events::drag::Strip {
    drag_event().strip.unwrap()
}

fn drag_server(listener: &LoopbackListener) -> App {
    let mut server = server(listener);
    (server.world_mut().resource_mut::<Server>()).set_events(vec![drag_event()]);
    server
}

/// A player's game with the events' lobby and the drag strip.
fn drag_racer(listener: &LoopbackListener, name: &str, x: f32) -> App {
    use crate::events::{Events, Placed, lobby::LobbyPlugin};
    let mut app = player(listener, name, x);
    app.add_plugins(LobbyPlugin)
        .init_resource::<crate::car::Held>()
        .insert_resource(choosing())
        .insert_resource(Events {
            list: vec![Placed {
                event: drag_event().listed(),
                marker: Vec2::ZERO,
            }],
        });
    app
}

/// The server's clock now (s).
fn server_now(server: &App) -> f64 {
    server.world().resource::<Time<Real>>().elapsed_secs_f64()
}

/// Runs everyone until the server's clock is `after` past the run's green light.
fn until_green(all: &mut [&mut App], after: f64) {
    let green = round(all[1]).unwrap().run().unwrap().green;
    while server_now(all[0]) < green + after {
        run(all, 1);
    }
}

/// Moves a player's car (by hand) down the strip in `lane` from where its front axle
/// is to `to` metres past the start beam, 8 m every 3 frames, everyone's games running.
fn drive_strip(all: &mut [&mut App], who: usize, lane: usize, to: f32) {
    let strip = drag_strip();
    let mut front = strip.front(&car(all[who]));
    let front_z = car(all[who]).setup.front_z;
    while front < to {
        front = (front + 8.0).min(to);
        let (p, _) = strip.stage(lane, front_z + front + 0.3);
        teleport(all[who], move |car| {
            car.body.position = Vec3::new(p.x, car.body.position.y, p.y);
            car.body.velocity = Vec3::NEG_Z * 20.0;
        });
        run(all, 3);
    }
    // (Stopped past the line.)
    teleport(all[who], move |car| car.body.velocity = Vec3::ZERO);
    run(all, 3);
}

/// The timeslip in the lobby a player is back in.
fn timeslip(app: &App) -> crate::events::drag::Timeslip {
    use crate::events::round::{Outcome, Phase};
    let round = round(app).expect("in a lobby");
    match round.phase {
        Phase::Lobby {
            last: Some(Outcome::Drag(slip)),
        } => slip,
        phase => panic!("no timeslip: {phase:?}"),
    }
}

/// A drag race alone, driven by the player's own game: into the lobby on the marker,
/// started alone; staged in the left lane with the front axle just before the beam,
/// held only while the car settles, never by R; first gear, then the gas at the green,
/// up through the gears; every mark on the slip, timed by the server; braked past the
/// line, back in the lobby by the marker with the slip. Again, leaving before the
/// green: a red light.
#[test]
fn a_drag_race_alone_runs_from_the_tree_to_the_timeslip() {
    use crate::car::{Held, ResetRule};
    use crate::events::drag::{ROLLOUT, SETTLE, SHUTDOWN_TIME, Settings, Verdict};
    use crate::events::round::{Action, Game};
    use crate::input::WheelInput;
    let listener = LoopbackListener::default();
    let mut server = drag_server(&listener);
    let mut anna = drag_racer(&listener, "Anna", 0.0);
    let mut all = [&mut server, &mut anna];
    run(&mut all, 20);
    act(all[1], Action::Enter(0));
    run(&mut all, 5);
    let lobby = round(all[1]).unwrap();
    assert_eq!(lobby.game, Game::Drag(Settings::default()));
    act(all[1], Action::Start);
    run(&mut all, 10);
    let running = round(all[1]).unwrap();
    let lanes = &running.run().expect("a run alone").lanes;
    assert_eq!(lanes.len(), 1);
    assert_eq!((lanes[0].name.as_str(), lanes[0].ai), ("Anna", false));
    // Staged: the front axle just before the beam, in the left lane.
    let strip = drag_strip();
    let staged = car(all[1]).clone();
    assert!((strip.front(&staged) + ROLLOUT).abs() < 0.05);
    let (_, right) = strip.along(staged.body.position.xz());
    assert!((right - strip.lane_offset(0)).abs() < 0.05, "{right}");
    assert!(all[1].world().resource::<Held>().0, "held to settle");
    let rules = &connection(all[1]).view.as_ref().unwrap().rules;
    let crate::events::round::Phase::Running { start, .. } = running.phase else {
        unreachable!()
    };
    assert_eq!(rules.held_until.map(|t| t.at), Some(start + SETTLE));
    assert!(rules.private && !rules.ghost_players);
    assert_eq!(rule(all[0], all[1]), ResetRule::Never);
    run(&mut all, (SETTLE / FRAME) as usize + 5);
    assert!(!all[1].world().resource::<Held>().0, "nothing holds it now");
    // First gear in; at the green, the gas.
    let wheel = |app: &mut App, set: &dyn Fn(&mut WheelInput)| {
        set(&mut app.world_mut().resource_mut::<WheelInput>());
    };
    wheel(all[1], &|w| w.shift_up = true);
    run(&mut all, 1);
    wheel(all[1], &|w| w.shift_up = false);
    until_green(&mut all, 0.0);
    assert!(
        (strip.front(&car(all[1])) + ROLLOUT).abs() < 0.05,
        "it stood"
    );
    // The tree in Anna's world as the server shows it, green on her car's timeline (her
    // lane's column: the stage lamps and the green lit); the other lane's dark.
    {
        use crate::events::view::ObjectKind;
        let connection = connection(all[1]);
        let view = connection.view.as_ref().expect("a view");
        let lamps = (view.objects.iter())
            .find_map(|object| match &object.kind {
                ObjectKind::LampTree { lamps, .. } => Some(lamps),
                _ => None,
            })
            .expect("the tree");
        let now = all[1].world().resource::<Time<Real>>().elapsed_secs_f64();
        let lit: Vec<bool> = (lamps.iter())
            .map(|lamp| crate::events::objects::lit(connection, &lamp.lamp, now))
            .collect();
        let anna = [true, true, true, true, false, false, false, true, false];
        assert_eq!(lit[..9], anna);
        assert!(lit[9..].iter().all(|&on| !on));
    }
    assert_eq!(
        round(all[1]).unwrap().run().unwrap().lanes[0].slip,
        default()
    );
    wheel(all[1], &|w| w.throttle = Some(1.0));
    let mut frames = 0;
    while round(all[1])
        .unwrap()
        .run()
        .is_some_and(|run| run.lanes[0].slip.elapsed().is_none())
    {
        // Up a gear near the redline.
        let up = {
            let car = car(all[1]);
            car.drivetrain.rpm > car.setup.engine.redline_rpm() - 400.0
                && car.drivetrain.selected_gear() < car.setup.engine.top_gear()
        };
        wheel(all[1], &|w| w.shift_up = up);
        run(&mut all, 1);
        frames += 1;
        assert!(frames < 40 * 60, "not down the strip");
    }
    wheel(all[1], &|w| {
        (w.throttle, w.brake, w.shift_up) = (None, Some(1.0), false)
    });
    let slip = round(all[1]).unwrap().run().unwrap().lanes[0].slip;
    println!("Anna's own run: {slip:?}");
    let reaction = slip.reaction.unwrap();
    assert!((0.1..1.5).contains(&reaction), "{reaction}");
    let marks: Vec<f32> = slip.marks.iter().map(|mark| mark.unwrap()).collect();
    assert!(marks.windows(2).all(|pair| pair[0] < pair[1]), "{marks:?}");
    assert!((14.0..24.0).contains(&marks[4]), "{marks:?}");
    let [eighth, trap] = slip.speeds.map(Option::unwrap);
    assert!(eighth > 20.0 && trap > eighth, "{eighth} {trap}");
    // Over once it has braked: back by the marker, the slip in the lobby.
    run(&mut all, (SHUTDOWN_TIME / FRAME) as usize + 20);
    let ended = timeslip(all[1]);
    assert_eq!((ended.winner, ended.verdict), (None, Verdict::Solo));
    assert_eq!(ended.lanes[0].slip, slip);
    assert!(
        car(all[1]).body.position.xz().length() < 20.0,
        "by the marker"
    );
    wheel(all[1], &|w| w.brake = None);
    // Again, off before the green: a red light, shown at once.
    act(all[1], Action::Start);
    run(&mut all, (SETTLE / FRAME) as usize + 15);
    wheel(all[1], &|w| w.shift_up = true);
    run(&mut all, 1);
    wheel(all[1], &|w| (w.shift_up, w.throttle) = (false, Some(1.0)));
    run(&mut all, 90);
    let early = round(all[1]).unwrap().run().unwrap().lanes[0].slip;
    assert!(early.red_light(), "{early:?}");
    assert!(server_now(all[0]) < round(all[1]).unwrap().run().unwrap().green);
    // Leaving ends it.
    act(all[1], Action::Leave);
    // (Out, and at once in a new lobby: the test's game holds Enter on the marker.)
    run(&mut all, 10);
    let after = round(all[1]);
    assert!(after.is_none_or(|r| !r.running() && r.last().is_none()));
    assert!(
        car(all[1]).body.position.xz().length() < 20.0,
        "by the marker"
    );
}

/// A drag race against the AI: alone in the lobby, the host adds an opponent (a trim
/// and a difficulty); started, it's a player of the server's own staged in the other
/// lane, which launches, shifts and brakes by itself; first over the line wins; then
/// it's gone, and still set for the next run.
#[test]
fn a_drag_race_against_the_ai_runs_from_the_lobby_to_the_timeslip() {
    use crate::events::drag::{QUARTER, ROLLOUT, SHUTDOWN_TIME, Settings, Verdict};
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    use crate::events::view::Act;
    let listener = LoopbackListener::default();
    let mut server = drag_server(&listener);
    let mut anna = drag_racer(&listener, "Anna", 0.0);
    let mut all = [&mut server, &mut anna];
    run(&mut all, 20);
    act(all[1], Action::Enter(0));
    run(&mut all, 5);
    let settings = Settings {
        ai: Some(AiDriver { trim: 9999 }),
        ai_skill: 1,
        ..default()
    };
    act(all[1], Action::Game(Game::Drag(settings)));
    run(&mut all, 5);
    let start = crate::events::ai::start_trim(&crate::catalogue::builtin());
    let lobby = *round(all[1]).unwrap().game.drag().unwrap();
    assert_eq!(lobby.ai, Some(AiDriver { trim: start }), "a trim it has");
    // Off and on again in the lobby's menu: the start car.
    menu_act(all[1], "Race an AI driver", Act::Toggle(false));
    run(&mut all, 5);
    assert_eq!(round(all[1]).unwrap().game.drag().unwrap().ai, None);
    assert!(row(all[1], "Its car").is_none());
    menu_act(all[1], "Race an AI driver", Act::Toggle(true));
    run(&mut all, 5);
    let lobby = *round(all[1]).unwrap().game.drag().unwrap();
    assert_eq!(lobby.ai, Some(AiDriver { trim: start }));
    assert!(row(all[1], "Its car").is_some());
    assert!(row(all[1], "Race the AI opponent").is_some());
    assert!(bots(all[0]).is_empty(), "not there before the start");
    act(all[1], Action::Start);
    run(&mut all, 10);
    let running = round(all[1]).unwrap();
    let ids = bots(all[0]);
    assert_eq!(&running.players[1..], &ids[..]);
    let lanes = running.run().unwrap().lanes.clone();
    let name = crate::events::ai::name(0);
    assert_eq!((lanes[1].name.as_str(), lanes[1].ai), (&*name, true));
    // Anna sees it staged in the right lane, with its name.
    let strip = drag_strip();
    let seen = remote(all[1]);
    assert_eq!(seen.len(), 1);
    let tag = crate::events::racing::marked(&name, true);
    assert_eq!(seen[0].3.as_deref(), Some(&*tag));
    let (along, right) = strip.along(seen[0].1.xz());
    assert!((right - strip.lane_offset(1)).abs() < 0.1, "{right}");
    assert!((-4.0..0.0).contains(&along), "{along}");
    // It stands until the green, then goes; Anna goes a second after it.
    until_green(&mut all, -0.2);
    let standing = strip.along(remote(all[1])[0].1.xz()).0;
    assert!((standing - along).abs() < ROLLOUT, "it stood: {standing}");
    until_green(&mut all, 1.0);
    drive_strip(&mut all, 1, 0, QUARTER + 20.0);
    // Until the AI is over the line and has braked.
    let mut frames = 0;
    while round(all[1]).unwrap().running() {
        run(&mut all, 1);
        frames += 1;
        assert!(frames < 45 * 60, "{:?}", round(all[1]).unwrap().run());
    }
    let slip = timeslip(all[1]);
    // The lobby shows it as a table under its heading.
    let shown = menu(all[1]).expect("the lobby");
    let table = |row: &crate::events::view::Row| {
        matches!(row.kind, crate::events::view::RowKind::Table { .. })
    };
    assert!(shown.rows.iter().any(table), "the timeslip in the lobby");
    println!("Against the AI: {}; {:?}", slip.text(), slip.lanes[1].slip);
    assert_eq!((slip.winner, slip.verdict), (Some(0), Verdict::First));
    let theirs = slip.lanes[1].slip;
    let reaction = theirs.reaction.unwrap();
    assert!((0.15..0.45).contains(&reaction), "medium: {reaction}");
    assert!(
        (14.0..24.0).contains(&theirs.elapsed().unwrap()),
        "{theirs:?}"
    );
    assert!(
        frames as f64 * FRAME > SHUTDOWN_TIME,
        "it had time to brake"
    );
    // Gone, and still set for the next run.
    run(&mut all, 5);
    assert!(bots(all[0]).is_empty());
    let after = round(all[1]).unwrap();
    assert_eq!(after.players.len(), 1);
    assert_eq!(
        after.game.drag().unwrap().ai,
        Some(AiDriver { trim: start })
    );
    assert!(remote(all[1]).is_empty());
}

/// Anna, Ben and Cleo at the strip: Anna in the lobby with an AI opponent set, Ben
/// joining her (the AI gone for good), Cleo a lobby of her own.
fn at_the_strip(listener: &LoopbackListener) -> [App; 4] {
    use crate::events::drag::Settings;
    use crate::events::race::AiDriver;
    use crate::events::round::{Action, Game};
    let mut server = drag_server(listener);
    let mut anna = drag_racer(listener, "Anna", 0.0);
    let mut ben = drag_racer(listener, "Ben", 4.0);
    let mut cleo = drag_racer(listener, "Cleo", 8.0);
    let mut all = [&mut server, &mut anna, &mut ben, &mut cleo];
    run(&mut all, 20);
    act(all[1], Action::Enter(0));
    run(&mut all, 5);
    let with_ai = Action::Game(Game::Drag(Settings {
        ai: Some(AiDriver { trim: 0 }),
        ..default()
    }));
    act(all[1], with_ai.clone());
    run(&mut all, 5);
    assert!(round(all[1]).unwrap().game.drag().unwrap().ai.is_some());
    act(all[2], Action::Enter(0));
    run(&mut all, 5);
    let lobby = round(all[2]).unwrap();
    assert_eq!(lobby.players.len(), 2);
    assert_eq!(lobby.game.drag().unwrap().ai, None, "Ben took its place");
    // No AI opponent with two players, whatever the host asks.
    act(all[1], with_ai);
    act(all[3], Action::Enter(0));
    run(&mut all, 5);
    assert_eq!(round(all[1]).unwrap().game.drag().unwrap().ai, None);
    assert_eq!(round(all[1]).unwrap().players.len(), 2);
    let hers = round(all[3]).expect("a lobby of her own");
    assert_eq!(hers.players.len(), 1);
    assert_eq!(hers.host, hers.players[0]);
    [server, anna, ben, cleo]
}

/// A second player takes the AI opponent's place (a third gets a lobby of their own):
/// the two staged side by side, a lane each, seeing each other; Ben leaves before the
/// green and Anna after it: she wins on his red light, though he's over the line
/// first. Both back in the lobby with the slip.
#[test]
fn a_second_player_takes_the_ai_opponents_place() {
    use crate::events::drag::{QUARTER, SHUTDOWN_TIME, Verdict};
    use crate::events::round::Action;
    let listener = LoopbackListener::default();
    let [mut server, mut anna, mut ben, mut cleo] = at_the_strip(&listener);
    let mut all = [&mut server, &mut anna, &mut ben, &mut cleo];
    act(all[2], Action::Start);
    run(&mut all, 5);
    assert!(!round(all[1]).unwrap().running(), "Anna starts it");
    act(all[1], Action::Start);
    run(&mut all, 10);
    let run_ = round(all[2]).unwrap().run().cloned().expect("running");
    let names: Vec<&str> = run_.lanes.iter().map(|lane| lane.name.as_str()).collect();
    assert_eq!(names, ["Anna", "Ben"]);
    assert!(bots(all[0]).is_empty());
    let strip = drag_strip();
    for (who, lane) in [(1, 0), (2, 1)] {
        let (_, right) = strip.along(car(all[who]).body.position.xz());
        assert!((right - strip.lane_offset(lane)).abs() < 0.05, "{right}");
        let seen = remote(all[who]);
        assert_eq!(seen.len(), 1, "the other one, not Cleo");
        let (_, right) = strip.along(seen[0].1.xz());
        assert!((right - strip.lane_offset(1 - lane)).abs() < 0.2, "{right}");
    }
    assert!(
        round(all[3]).is_some_and(|round| !round.running()),
        "Cleo waits"
    );
    // Ben goes before the green, Anna after.
    until_green(&mut all, -0.5);
    drive_strip(&mut all, 2, 1, QUARTER + 20.0);
    let early = round(all[1]).unwrap().run().unwrap().lanes[1].slip;
    assert!(early.red_light() && early.elapsed().is_some(), "{early:?}");
    until_green(&mut all, 0.3);
    drive_strip(&mut all, 1, 0, QUARTER + 20.0);
    run(&mut all, (SHUTDOWN_TIME / FRAME) as usize + 20);
    let slip = timeslip(all[1]);
    assert_eq!(slip, timeslip(all[2]));
    assert_eq!((slip.winner, slip.verdict), (Some(0), Verdict::RedLight));
    assert!(slip.lanes[0].slip.total() > slip.lanes[1].slip.total());
    assert_eq!(slip.text(), "Anna wins: Ben left before the green");
    assert_eq!(round(all[1]).unwrap().players.len(), 2, "both in the lobby");
    assert_eq!(round(all[3]).unwrap().players.len(), 1, "Cleo in hers");
}

/// Leaving a drag race mid-run: Ben is out at once, back by the marker in the normal
/// world; Anna runs on and wins once she's over the line.
#[test]
fn leaving_a_drag_race_mid_run_gives_it_to_the_other() {
    use crate::events::drag::{QUARTER, SHUTDOWN_TIME, Verdict};
    use crate::events::round::Action;
    let listener = LoopbackListener::default();
    let [mut server, mut anna, mut ben, mut cleo] = at_the_strip(&listener);
    let mut all = [&mut server, &mut anna, &mut ben, &mut cleo];
    act(all[1], Action::Start);
    run(&mut all, 10);
    until_green(&mut all, 0.3);
    drive_strip(&mut all, 2, 1, 100.0);
    act(all[2], Action::Leave);
    run(&mut all, 10);
    // (Out, and at once in Cleo's lobby: the test's game holds Enter on the marker.)
    let after = round(all[2]);
    assert!(after.is_none_or(|r| !r.running() && r.players.len() == 2));
    assert!(
        car(all[2]).body.position.xz().length() < 20.0,
        "by the marker"
    );
    let run_ = round(all[1]).unwrap().run().cloned().expect("Anna runs on");
    assert!(run_.lanes[1].left && !run_.lanes[0].left);
    // Back in the normal world, Ben sees Cleo by the marker, not Anna on the strip.
    let seen = remote(all[2]);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0].1.xz().length() < 20.0);
    drive_strip(&mut all, 1, 0, QUARTER + 20.0);
    run(&mut all, (SHUTDOWN_TIME / FRAME) as usize + 20);
    let slip = timeslip(all[1]);
    assert_eq!((slip.winner, slip.verdict), (Some(0), Verdict::Alone));
    assert_eq!(slip.text(), "Anna wins: Ben didn't finish");
    assert_eq!(round(all[1]).unwrap().players.len(), 1);
}
