//! Engine maps the server bakes (the engine shop, trial builds) and dyno runs.

use super::*;

/// The server with an engine shop where players start.
pub(super) fn with_engine_shop(server: &mut App) {
    let shop = crate::shops::Shop {
        kind: crate::shops::ShopKind::named("engine"),
        name: "Engines".to_string(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: vec!["*-series.pistons.*".into()],
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
}

/// Asks the engine shop to bore `app`'s car's engine 0.75 mm over (`Parts::bore` 3), with new
/// pistons to match: an engine whose maps have to be baked.
pub(super) fn rebore(app: &mut App) {
    let catalogue = car(app).setup.build.catalogue.clone();
    let tree = car(app).setup.car.clone();
    let engine = crate::fitting::path_of(&catalogue, &tree, crate::items::Kind::LongBlock).unwrap();
    let pistons = crate::items::by_id(&catalogue, "b-series.pistons.b16").unwrap() as u16;
    let pistons_at = crate::fitting::path_of(
        &catalogue,
        &tree,
        crate::items::Kind::EnginePart(crate::catalogue::PISTONS),
    )
    .unwrap();
    app.world_mut().resource_mut::<Connection>().work(vec![
        crate::fitting::Work::Rebore {
            at: engine,
            size: 3,
        },
        crate::fitting::Work::Fit {
            slots: vec![pistons_at],
            supply: crate::fitting::Supply::Part {
                def: pistons,
                variant: 3,
                paint: 0,
            },
            keep: Vec::new(),
        },
    ]);
}

#[test]
fn the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    with_engine_shop(&mut server);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    let was = car(&mut anna).setup.engine.parts.hardware();
    rebore(&mut anna);
    run(&mut [&mut server, &mut anna], 10);
    // The car runs on as it was while the server bakes the new engine's maps.
    let pending = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        peers.single(server.world()).unwrap().shadow.pending()
    };
    assert!(pending(&mut server));
    assert_eq!(car(&mut anna).setup.engine.parts.hardware(), was);
    assert!(connection(&anna).refused.is_some());
    let started = std::time::Instant::now();
    while car(&mut anna).setup.engine.parts.bore != 3 {
        assert!(started.elapsed().as_secs() < 300, "never baked");
        std::thread::sleep(Duration::from_millis(50));
        run(&mut [&mut server, &mut anna], 2);
    }
    assert!(!pending(&mut server));
    let now = car(&mut anna).setup.engine.parts.hardware();
    assert!(now.displacement() > was.displacement());
    // The maps came from the server (the game bakes none for its car).
    let print = crate::physics::engine::maps::fingerprint(&now);
    assert!(
        server
            .world()
            .resource::<crate::net::bakes::BakedMaps>()
            .packed(print)
            .is_some()
    );
}

/// `app`'s car's engine with the intake cam advanced `degrees` (a trial at the dyno).
fn cam_advanced(app: &mut App, degrees: f32) -> crate::physics::engine::parts::Parts {
    let mut parts = car(app).setup.engine.parts.clone();
    parts.intake_timing = degrees;
    parts
}

/// Bakes on `server` that a test finishes by hand (`finish_bake`): each one
/// started, with what it bakes.
pub(super) fn bakes_by_hand(server: &mut App) -> Arc<Mutex<Vec<(EngineHardware, Baking)>>> {
    let started: Arc<Mutex<Vec<(EngineHardware, Baking)>>> = Arc::default();
    let start = started.clone();
    server.insert_resource(crate::net::bakes::BakedMaps::started_by(Box::new(
        move |hardware, _| {
            let baking = Baking::default();
            start.lock().unwrap().push((hardware, baking.clone()));
            baking
        },
    )));
    started
}

/// A bake started by `bakes_by_hand` finished (with blank maps).
pub(super) fn finish_bake((hardware, baking): &(EngineHardware, Baking)) {
    let maps = crate::physics::engine::maps::EngineMaps::blank();
    let packed = crate::physics::engine::store::pack(&maps.to_text(hardware));
    *baking.lock().unwrap() = Some((maps, packed));
}

/// The server's answer to `app`'s `bake_for`, once it came (running `apps`, waiting in
/// real time for the bake).
fn baked_for(
    apps: &mut [&mut App],
    app: usize,
) -> (
    u64,
    Result<crate::physics::engine::maps::EngineMaps, String>,
) {
    let started = std::time::Instant::now();
    loop {
        if let Some(answer) = apps[app]
            .world_mut()
            .resource_mut::<Connection>()
            .baked_for
            .take()
        {
            return answer;
        }
        assert!(started.elapsed().as_secs() < 300, "never answered");
        std::thread::sleep(Duration::from_millis(20));
        run(apps, 1);
    }
}

/// A build tried at the dyno (`ToServer::BakeFor`): the server bakes its maps once and
/// sends them; asked again, by another player too, it sends them at once. Parts that
/// aren't the car's engine only set otherwise are refused. (The bake finished by hand:
/// a real one is in `the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs`.)
#[test]
fn the_server_bakes_a_trial_build_once_for_everyone() {
    use crate::physics::engine::maps::fingerprint;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let started = bakes_by_hand(&mut server);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 10.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let trials = |server: &App| {
        server
            .world()
            .resource::<crate::net::bakes::BakedMaps>()
            .running()
    };
    let tried = cam_advanced(&mut anna, 4.0);
    let print = fingerprint(&tried.hardware());
    anna.world_mut()
        .resource_mut::<Connection>()
        .bake_for(&tried);
    run(&mut [&mut server, &mut anna, &mut ben], 3);
    assert_eq!(trials(&server), 1);
    finish_bake(&started.lock().unwrap()[0]);
    let (answered, maps) = baked_for(&mut [&mut server, &mut anna, &mut ben], 1);
    assert_eq!(answered, print);
    assert!(maps.is_ok());
    assert_eq!(trials(&server), 0);
    let baked = server.world().resource::<crate::net::bakes::BakedMaps>();
    assert!(baked.packed(print).is_some());
    // Ben tries the same: sent at once, nothing baked again.
    let same = cam_advanced(&mut ben, 4.0);
    ben.world_mut().resource_mut::<Connection>().bake_for(&same);
    run(&mut [&mut server, &mut anna, &mut ben], 3);
    assert_eq!(trials(&server), 0);
    let (answered, maps) = (ben.world_mut().resource_mut::<Connection>().baked_for)
        .take()
        .expect("sent at once");
    assert_eq!(answered, print);
    assert!(maps.is_ok());
    // A rebored block isn't the dyno's to try: refused, saying why.
    let mut bored = cam_advanced(&mut anna, 4.0);
    bored.bore = 2;
    anna.world_mut()
        .resource_mut::<Connection>()
        .bake_for(&bored);
    run(&mut [&mut server, &mut anna, &mut ben], 3);
    let (_, refused) = (anna.world_mut().resource_mut::<Connection>().baked_for)
        .take()
        .expect("refused at once");
    assert!(refused.is_err_and(|why| !why.is_empty()));
    assert_eq!(trials(&server), 0);
    assert_eq!(started.lock().unwrap().len(), 1, "baked once");
}

/// Three players try builds at the dyno at once: two bake, the third waits for one of
/// them to finish.
#[test]
fn the_server_bakes_two_trial_builds_at_a_time() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let started = bakes_by_hand(&mut server);
    let mut players: Vec<App> = (0..3)
        .map(|i| player(&listener, &format!("P{i}"), 10.0 * i as f32))
        .collect();
    let mut apps: Vec<&mut App> = std::iter::once(&mut server)
        .chain(players.iter_mut())
        .collect();
    run(&mut apps, 60);
    let mut prints = Vec::new();
    for (i, app) in apps.iter_mut().skip(1).enumerate() {
        let tried = cam_advanced(app, 2.0 + 2.0 * i as f32);
        prints.push(crate::physics::engine::maps::fingerprint(&tried.hardware()));
        app.world_mut()
            .resource_mut::<Connection>()
            .bake_for(&tried);
        run(std::slice::from_mut(app), 1);
    }
    run(&mut apps, 3);
    let running = |apps: &[&mut App]| {
        (apps[0].world())
            .resource::<crate::net::bakes::BakedMaps>()
            .running()
    };
    assert_eq!(running(&apps), 2);
    assert_eq!(started.lock().unwrap().len(), 2);
    // One finishes: its player gets the maps, and the third starts.
    let first = started.lock().unwrap()[0].clone();
    let done = crate::physics::engine::maps::fingerprint(&first.0);
    finish_bake(&first);
    run(&mut apps, 3);
    let answered: Vec<bool> = (apps.iter_mut().skip(1))
        .map(|app| {
            (app.world_mut().resource_mut::<Connection>().baked_for)
                .take()
                .is_some()
        })
        .collect();
    let expected: Vec<bool> = prints.iter().map(|&print| print == done).collect();
    assert_eq!(answered, expected);
    assert_eq!(expected.iter().filter(|&&done| done).count(), 1);
    assert_eq!(running(&apps), 2);
    assert_eq!(started.lock().unwrap().len(), 3);
}

/// At the dyno, a cam advanced that has no maps here: the game asks the server, waits,
/// and fits the maps it sends (keeping them in the cache). (The server's bake finished
/// by hand.)
#[test]
fn the_dyno_fits_a_cam_change_with_the_servers_maps() {
    use crate::dyno::DynoView;
    crate::physics::engine::maps::game_side_here();
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let started = bakes_by_hand(&mut server);
    let mut anna = player(&listener, "Anna", 0.0);
    anna.add_systems(Update, crate::dyno::wait_for_maps)
        .init_resource::<DynoView>();
    run(&mut [&mut server, &mut anna], 60);
    let tried = cam_advanced(&mut anna, -3.0);
    let hardware = tried.hardware();
    crate::workshop::forget(&hardware);
    let mut view = DynoView::with_car(car(&mut anna).clone());
    view.try_parts(tried.clone());
    assert!(view.waiting().0, "nothing here to fit at once");
    anna.insert_resource(view);
    let mut frames = 0;
    while anna.world().resource::<DynoView>().waiting().0 {
        if let Some(bake) = started.lock().unwrap().first() {
            finish_bake(bake);
        }
        frames += 1;
        assert!(frames < 300, "never fitted");
        run(&mut [&mut server, &mut anna], 1);
    }
    let view = anna.world().resource::<DynoView>();
    assert_eq!(view.waiting().1, "Fitted.");
    let (on, _) = view.on_rollers().expect("the car on the rollers");
    assert_eq!(on.setup.engine.parts, tried);
    assert_eq!(on.setup.engine.build.hardware, hardware);
    assert!(crate::workshop::at_hand(&hardware).is_some(), "cached");
    // Nothing baked on the game's side (this thread runs the game and the server; the
    // server bakes on threads of its own).
    assert_eq!(crate::physics::engine::maps::stray_bakes(), 0);
}

/// Maps that come while a run is asked for or under way wait for its end: fitted, they'd stop the
/// copy's engine in the middle of it.
#[test]
fn maps_that_come_during_a_dyno_run_wait_for_its_end() {
    use crate::dyno::DynoView;
    crate::physics::engine::maps::game_side_here();
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let started = bakes_by_hand(&mut server);
    let mut anna = player(&listener, "Anna", 0.0);
    anna.add_systems(Update, crate::dyno::wait_for_maps)
        .init_resource::<DynoView>();
    run(&mut [&mut server, &mut anna], 60);
    let was = car(&mut anna).setup.engine.parts.clone();
    let tried = cam_advanced(&mut anna, -5.0);
    crate::workshop::forget(&tried.hardware());
    into_dyno(&mut anna);
    let mut view = anna.world_mut().resource_mut::<DynoView>();
    view.try_parts(tried.clone());
    run(&mut [&mut server, &mut anna], 10);
    // (Without the room's `start` the server's answer to it isn't taken up yet.)
    ask_run(&mut anna, false);
    finish_bake(started.lock().unwrap().first().expect("a bake"));
    run(&mut [&mut server, &mut anna], 60);
    assert!(connection(&anna).baked_for.is_some(), "the maps came");
    let fitted = |anna: &App| {
        let view = anna.world().resource::<DynoView>();
        let (on, _) = view.on_rollers().expect("the car on the rollers");
        (view.waiting().0, on.setup.engine.parts.clone())
    };
    assert!(fitted(&anna) == (true, was), "fitted during the run");
    // The run over (this one refused: there's no dyno here), they go in.
    anna.add_systems(Update, crate::dyno::start);
    run(&mut [&mut server, &mut anna], 10);
    assert!(fitted(&anna) == (false, tried), "not fitted after it");
}

/// A player's game as the dyno's room has it: with the copy of their car on the
/// rollers, the driver away from the wheel.
fn into_dyno(player: &mut App) {
    let copy = car(player).clone();
    player.insert_resource(crate::dyno::DynoView::with_car(copy));
    player.world_mut().resource_mut::<crate::car::Away>().0 = true;
}

/// The player's game asks for a run, as the room's window does.
fn ask_run(player: &mut App, hold: bool) {
    let world = player.world_mut();
    world.resource_scope(|world, mut view: Mut<crate::dyno::DynoView>| {
        world.resource_scope(|world, mut connection: Mut<Connection>| {
            let mut cars = world.query::<&mut Car>();
            let mut car = cars.single_mut(world).unwrap();
            view.ask_run(&mut car, &mut connection, hold);
        });
    });
}

/// The server's car of its only player: fuel (L), engine damage, where it stands, and
/// the speed of the rollers it's on (m/s), if it's on a dyno's.
fn servers_car(
    server: &mut App,
) -> (
    f32,
    crate::physics::engine::damage::Damage,
    Vec3,
    Option<f32>,
) {
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let shadow = &peers.single(server.world()).unwrap().shadow;
    let car = shadow.latest().expect("the server's car");
    (
        car.fuel.litres(),
        car.drivetrain.engine.damage,
        car.body.position,
        shadow.on_rollers(),
    )
}

/// A dyno run is the server's: asked for, it runs its own car on the rollers where it
/// stands (only at a dyno), built as the room set it, and what the run wore and burnt
/// is the car's afterwards, in the player's game too; the game's copy shows the same
/// run. Leaving the room ends a run under way. The engine is off in the room (switched
/// off going in): a run starts it, and it's off again after; out of the room it runs.
#[test]
fn a_dyno_run_is_the_servers() {
    use crate::dyno::DynoView;
    use crate::dyno::rollers::Stage;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // (Parts for hardware the factory doesn't fit.)
    every_variant(&mut server);
    let shops = [
        (crate::shops::ShopKind::named("car"), Vec2::ZERO),
        (crate::shops::ShopKind::Dyno, Vec2::new(40.0, 0.0)),
    ];
    let shops = shops.map(|(kind, at)| crate::shops::Shop {
        name: kind.word().into(),
        kind,
        at,
        heading: 0.0,
        sells: vec!["ecu.*".into()],
    });
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(shops.to_vec()));
    let mut anna = player(&listener, "Anna", 0.0);
    anna.init_resource::<DynoView>()
        .init_resource::<crate::logs::view::DynoLog>()
        .add_systems(Update, (crate::dyno::start, crate::dyno::run).chain());
    run(&mut [&mut server, &mut anna], 60);
    fit_ecu(&mut server, &mut anna, "ecu.programmable-4");
    let view = |anna: &App| {
        let (said, stage) = anna.world().resource::<DynoView>().run_state();
        (said.to_string(), stage)
    };

    // Away from a dyno, no run.
    into_dyno(&mut anna);
    run(&mut [&mut server, &mut anna], 30);
    ask_run(&mut anna, false);
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(view(&anna), ("Stop at a dyno for a run.".to_string(), None));
    assert_eq!(servers_car(&mut server).3, None);
    anna.world_mut().resource_mut::<crate::car::Away>().0 = false;

    // At the dyno, in its room, the copy tuned (a lower rev limit, the spark far too
    // early): the server runs its car so tuned.
    let terrain = Terrain::flat();
    let spot = crate::net::shadow::Spot {
        at: Vec2::new(40.0, 0.0),
        yaw: 0.0,
        parked: true,
        hold: 0.0,
        start: false,
    };
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    peer.shadow.put(&terrain, spot);
    run(&mut [&mut server, &mut anna], 60);
    into_dyno(&mut anna);
    run(&mut [&mut server, &mut anna], 30);
    let running = |server: &mut App, anna: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let peer = peers.single(server.world()).unwrap();
        let theirs = peer.shadow.latest().unwrap().drivetrain.running;
        (theirs, car(anna).drivetrain.running)
    };
    assert_eq!(
        running(&mut server, &mut anna),
        (false, false),
        "off in the room"
    );
    let (fuel, damage, at, _) = servers_car(&mut server);
    let limit = car(&mut anna).setup.engine.build.ecu.rev_limit - 2000.0;
    let mut dyno = anna.world_mut().resource_mut::<DynoView>();
    let ecu = &mut dyno.car_mut().unwrap().setup.engine.build.ecu;
    ecu.rev_limit = limit;
    let early = ecu.spark.values().iter().map(|v| v + 14.0).collect();
    let axes = ecu.spark.axes().to_vec();
    ecu.spark = crate::physics::engine::table::Table::from_parts(axes, early).unwrap();
    ask_run(&mut anna, false);
    run(&mut [&mut server, &mut anna], 300);
    assert_eq!(view(&anna).0, "");
    let speed = servers_car(&mut server).3.expect("on the rollers");
    assert!(speed > 1.0, "the rollers turn at {speed} m/s");
    assert!(
        running(&mut server, &mut anna).0,
        "the run started the engine"
    );
    let mut frames = 0;
    while view(&anna).1 != Some(Stage::Done) {
        run(&mut [&mut server, &mut anna], 1);
        frames += 1;
        assert!(frames < 60 * 90, "the run never ended");
    }
    run(&mut [&mut server, &mut anna], 30);
    let (after, worn, there, rolling) = servers_car(&mut server);
    assert_eq!(rolling, None, "off the rollers");
    assert!(after < fuel - 0.01, "{fuel} L before, {after} L after");
    assert_ne!(worn, damage, "the run wore nothing");
    assert!(there.distance(at) < 0.05, "moved from {at} to {there}");
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peer = peers.single(server.world()).unwrap();
    let spec = peer.shadow.spec().unwrap();
    assert_eq!(spec.ecu.rev_limit, limit);
    assert_eq!(
        running(&mut server, &mut anna),
        (false, false),
        "off after the run"
    );
    // The copy showed the same run, and the driven car is the server's (its engine off
    // again since, in the room).
    let dyno = anna.world().resource::<DynoView>();
    let (copy, _) = dyno.on_rollers().unwrap();
    let shown = copy.fuel.litres();
    assert!((shown - after).abs() < 1e-3, "{shown} L shown, {after} L");
    assert_eq!(copy.drivetrain.engine.damage, worn);
    let ours = car(&mut anna);
    let left = ours.fuel.litres();
    assert!(
        (left - after).abs() < 1e-3,
        "{left} L here, {after} L there"
    );
    assert_eq!(ours.drivetrain.engine.damage, worn);
    assert!(ours.parking_brake && ours.setup.engine.build.ecu.rev_limit == limit);

    // A hold goes on until the driver leaves the room: the car is the server's then.
    ask_run(&mut anna, true);
    run(&mut [&mut server, &mut anna], 600);
    assert_eq!(view(&anna), (String::new(), Some(Stage::Hold)));
    assert!(servers_car(&mut server).3.is_some_and(|speed| speed > 1.0));
    anna.insert_resource(DynoView::default());
    anna.world_mut().resource_mut::<crate::car::Away>().0 = false;
    run(&mut [&mut server, &mut anna], 60);
    let (held, _, there, rolling) = servers_car(&mut server);
    assert_eq!(rolling, None, "off the rollers");
    assert!(held < after, "the hold burnt nothing");
    assert!(there.distance(at) < 0.05, "moved from {at} to {there}");
    let ours = car(&mut anna);
    assert!((ours.fuel.litres() - held).abs() < 1e-3);
    assert!(ours.parking_brake && ours.drivetrain.gear == 0);
    assert_eq!(
        running(&mut server, &mut anna),
        (true, true),
        "running out of the room"
    );
}
