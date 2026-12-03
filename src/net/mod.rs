//! Multiplayer: each player simulates their own car and sends its state to a dedicated
//! server, which passes the states on to the players near it, with its traffic's alike;
//! a player shows them all as remote cars (see `client`), and has no traffic of their
//! own (see "Multiplayer" in the notes). `ServerPlugin` and `ClientPlugin` do nothing until there's a `Server` or a
//! `Connection` resource.

pub mod accounts;
pub mod client;
pub mod link;
#[cfg(not(target_arch = "wasm32"))]
pub mod local;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod logging;
pub mod map_file;
pub mod predict;
pub mod protocol;
#[cfg(not(target_arch = "wasm32"))]
pub mod quic;
pub mod remote;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod server;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod shadow;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod stash;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod trading;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod trials;
#[cfg(target_arch = "wasm32")]
pub mod web;
pub mod wire;
#[cfg(test)]
mod wire_bytes;

pub use client::{ChatLine, ClientPlugin, Connection, GhostPlayers, Status, WantsGhost};
#[cfg(any(test, not(target_arch = "wasm32")))]
pub use server::{MapPlayers, Presence, Server, ServerPlugin};

use bevy::time::{Fixed, Real, Time};

/// The UDP port servers listen on unless told otherwise.
pub const PORT: u16 = 4433;

/// The WebTransport address of a server given as `host`, `host:port` or a whole
/// `https://` address.
pub fn url(address: &str) -> String {
    let address = address.trim().trim_end_matches('/');
    let host = address.strip_prefix("https://").unwrap_or(address);
    // A port after the host (an IPv6 address is in brackets).
    let has_port = host.rsplit_once(':').is_some_and(|(before, port)| {
        !before.ends_with(':')
            && port.parse::<u16>().is_ok()
            && (!before.contains(':') || before.ends_with(']'))
    });
    if has_port {
        format!("https://{host}")
    } else {
        format!("https://{host}:{PORT}")
    }
}

/// Starts joining the server at `address` (see `url`); the link is there at once and
/// says what went wrong if it fails. Natively, `CAR_SIM_INSECURE=1` accepts any
/// certificate (a development server's throwaway one).
pub fn connect(address: &str) -> Box<dyn link::Link> {
    let url = url(address);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let verify = std::env::var_os("CAR_SIM_INSECURE").is_none();
        Box::new(quic::connect(&url, verify))
    }
    #[cfg(target_arch = "wasm32")]
    {
        Box::new(web::connect(&url))
    }
}

/// The app a server runs, 60 updates a second: the world with its traffic (`cars` around
/// each player) and `server` taking players. With `log`, it logs (the dedicated server;
/// in a game the game logs already).
#[cfg(any(test, not(target_arch = "wasm32")))]
pub fn server_app(
    server: Server,
    terrain: crate::terrain::Terrain,
    cars: usize,
    log: bool,
) -> bevy::app::App {
    use bevy::app::ScheduleRunnerPlugin;
    use bevy::prelude::*;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(
        std::time::Duration::from_secs_f64(1.0 / 60.0),
    )));
    if log {
        app.add_plugins(bevy::log::LogPlugin::default());
    }
    // The map goes in first, so `TerrainPlugin` doesn't load the built-in one.
    app.insert_resource(terrain)
        .add_plugins((
            crate::WorldPlugin,
            crate::traffic::TrafficPlugin,
            ServerPlugin,
        ))
        .insert_resource(server)
        .insert_resource(crate::traffic::Traffic { cars, ..default() });
    app
}

/// Runs a server's app on this thread until it exits.
#[cfg(any(test, not(target_arch = "wasm32")))]
pub fn run_server(mut app: bevy::app::App) -> bevy::app::AppExit {
    // One thread for the systems: there's little to do in each, and handing it to the
    // task pool's threads every frame cost more than the work (an idle server: 2.3 % of a
    // core, 0.6 % so; with traffic 5.5 %, 3.1 %); the VPS it runs on has one core anyway.
    for (_, schedule) in app
        .world_mut()
        .resource_mut::<bevy::ecs::schedule::Schedules>()
        .iter_mut()
    {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    }
    app.run()
}

/// How often a player's car's state is sent (per second).
pub const SEND_RATE: f64 = 30.0;
/// How far other players' cars are seen (m).
pub const NEAR: f32 = 600.0;
/// How often a car's state is passed on to a player within each distance of it (m, per
/// second); the last one reaches to `NEAR`.
pub const RATES: [(f32, f64); 3] = [(150.0, 30.0), (350.0, 10.0), (NEAR, 3.0)];

/// The time on our clock (s) that a car's state, as the last simulation step left it, is
/// from: the step's end, not now (now is up to a step later, unevenly from frame to
/// frame, which would make a steadily moving car seem to jerk).
pub fn stamp(real: &Time<Real>, fixed: &Time<Fixed>) -> f64 {
    real.elapsed_secs_f64() - fixed.overstep().as_secs_f64()
}

/// How fast the clock offset may rise (s per s): enough to follow a sender whose clock
/// runs slow (a few hundred parts per million at most) and a route that got slower for
/// good (20 ms in 4 s), slow enough that it stays near the quickest delivery however many
/// states come in.
const RISE: f64 = 0.005;
/// Our clock less a sender's, as low as it's been seen (the clocks' difference plus the
/// quickest a state came over), rising at most `RISE` per second towards later samples,
/// so a slower route or a slow clock is followed. By time, not per sample: how many
/// states come in (the traffic's share one clock) mustn't lift it off the quickest
/// delivery, or cars would be predicted to a time before their latest state.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ClockOffset(Option<(f64, f64)>);

impl ClockOffset {
    /// Takes in a state stamped `then` (their clock) arriving `now` (ours).
    pub(crate) fn heard(&mut self, then: f64, now: f64) {
        let sample = now - then;
        let offset = match self.0 {
            Some((offset, at)) if sample > offset => (offset + RISE * (now - at)).min(sample),
            _ => sample,
        };
        self.0 = Some((offset, now));
    }

    /// The time on their clock that it is `now` on ours, as quickly as states come.
    pub(crate) fn their(&self, now: f64) -> Option<f64> {
        self.0.map(|(offset, _)| now - offset)
    }

    /// The time on our clock that it was `then` on theirs (as quickly as states come).
    pub(crate) fn ours(&self, then: f64) -> Option<f64> {
        self.0.map(|(offset, _)| then + offset)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use bevy::prelude::*;
    use bevy::time::TimeUpdateStrategy;

    use super::client::{RemoteCar, Tag};
    use super::link::LoopbackListener;
    use super::shadow::Baking;
    use super::*;
    use crate::car::{Car, CarSetup};
    use crate::looks::{Looks, Motion};
    use crate::physics::engine::hardware::EngineHardware;
    use crate::terrain::{Spawn, Terrain};

    const FRAME: f64 = 1.0 / 60.0;

    fn app() -> App {
        app_on(Terrain::flat())
    }

    fn app_on(terrain: Terrain) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                FRAME,
            )))
            .insert_resource(terrain);
        app
    }

    fn server(listener: &LoopbackListener) -> App {
        let mut app = app();
        // Players' cars start at the origin, unless a test puts them elsewhere.
        let mut server = Server::new(listener.clone()).with_spawn(Spawn {
            at: Vec2::ZERO,
            heading: None,
        });
        server.trust_placements = true;
        app.add_plugins(ServerPlugin).insert_resource(server);
        app
    }

    /// A state a test put a player's car in (where it starts, moved by hand), to put on
    /// the server's (`ToServer::Put`, as the screenshots do).
    #[derive(Resource)]
    struct PutCar(Option<Vec<u8>>);

    fn put_car(mut put: ResMut<PutCar>, connection: Option<ResMut<Connection>>) {
        if let Some(mut connection) = connection
            && matches!(connection.status, Status::Joined { .. })
            && let Some(state) = put.0.take()
        {
            connection.say(&protocol::ToServer::Put { state });
        }
    }

    /// Changes a player's car by hand (`change`), here and on the server. Before the
    /// server started it (the game has none then), the state it's to start in.
    fn teleport(app: &mut App, change: impl FnOnce(&mut Car)) {
        let mut cars = app.world_mut().query::<&mut Car>();
        let state = match cars.single_mut(app.world_mut()) {
            Ok(mut car) => {
                change(&mut car);
                crate::snapshot::save(&*car)
            }
            Err(_) => {
                let start = app.world().resource::<PutCar>().0.clone();
                let mut car = Car::new(CarSetup::factory(0, 0), Vec3::ZERO, Quat::IDENTITY);
                assert!(crate::snapshot::load(&mut car, &start.expect("a start")));
                change(&mut car);
                crate::snapshot::save(&car)
            }
        };
        app.world_mut().resource_mut::<PutCar>().0 = Some(state);
    }

    /// A player in the start car at (x, 0), joined to the server behind `listener`.
    fn player(listener: &LoopbackListener, name: &str, x: f32) -> App {
        player_on(listener, name, Vec2::new(x, 0.0), Terrain::flat())
    }

    fn player_on(listener: &LoopbackListener, name: &str, at: Vec2, terrain: Terrain) -> App {
        player_over(listener.connect(), name, at, terrain)
    }

    /// The same, over `link`.
    fn player_over(link: impl link::Link + 'static, name: &str, at: Vec2, terrain: Terrain) -> App {
        player_facing(link, name, (at, 0.0), terrain)
    }

    /// The same, at a spot (map x and z, yaw).
    fn player_facing(
        link: impl link::Link + 'static,
        name: &str,
        (at, yaw): (Vec2, f32),
        terrain: Terrain,
    ) -> App {
        let car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, at.x, at.y, yaw);
        let connection = Connection::new(link, name, &terrain);
        let mut app = app_on(terrain);
        app.add_systems(Update, (crate::looks::show_cars, put_car))
            .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
            .init_resource::<crate::input::WheelInput>()
            .insert_resource(PutCar(Some(crate::snapshot::save(&car))))
            .insert_resource(connection);
        app
    }

    /// Every schedule of `app` on one thread, as the dedicated server runs them
    /// (`run_server`): tests run side by side, and handing the little work of each system
    /// to the shared task pool's threads cost far more than doing it.
    fn single_threaded(app: &mut App) {
        use bevy::ecs::schedule::{Schedules, SingleThreadedExecutor};
        #[derive(Resource)]
        struct OneThread;
        if app.world().contains_resource::<OneThread>() {
            return;
        }
        for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
        app.insert_resource(OneThread);
    }

    fn run(apps: &mut [&mut App], frames: usize) {
        for app in apps.iter_mut() {
            single_threaded(app);
        }
        for _ in 0..frames {
            for app in apps.iter_mut() {
                app.update();
            }
        }
    }

    /// The car a player drives.
    fn car(app: &mut App) -> Mut<'_, Car> {
        let entity = (app.world_mut().query_filtered::<Entity, With<Car>>())
            .single(app.world())
            .unwrap();
        app.world_mut().get_mut::<Car>(entity).unwrap()
    }

    /// The cars a player is sent: number, where, their looks and the name they show.
    fn remote(app: &mut App) -> Vec<(u32, Vec3, Option<Looks>, Option<String>)> {
        (app.world_mut()
            .query::<(&RemoteCar, &Transform, Option<&Looks>, Option<&Tag>)>())
        .iter(app.world())
        .map(|(car, transform, looks, tag)| {
            (
                car.id,
                transform.translation,
                looks.cloned(),
                tag.map(|tag| tag.0.clone()),
            )
        })
        .collect()
    }

    fn connection(app: &App) -> &Connection {
        app.world().resource::<Connection>()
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
            (anna.world_mut().resource_mut::<Connection>())
                .say(&protocol::ToServer::PutSpec { spec });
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

    /// The server with a shop of `kind` where players start.
    fn with_shop(server: &mut App, kind: crate::shops::ShopKind) {
        let shop = crate::shops::Shop {
            kind,
            name: "Shop".to_string(),
            at: Vec2::ZERO,
            sells: Vec::new(),
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
    }

    /// A shop of the player's game sets their car as `change` has its build (`shops::set`:
    /// shown at once, asked of the server): what it's built as now.
    fn set_build(
        player: &mut App,
        change: impl FnOnce(&mut crate::chassis::CarBuild),
    ) -> crate::chassis::CarBuild {
        let setup = car(player).setup.clone();
        let mut build = setup.build.clone();
        change(&mut build);
        let engine = setup.engine.clone();
        let set = setup.changed(build, engine.parts, engine.build);
        let world = player.world_mut();
        world.resource_scope(|world, mut connection: Mut<Connection>| {
            let mut cars = world.query::<&mut Car>();
            let mut car = cars.single_mut(world).unwrap();
            crate::shops::set(&mut car, set, &mut connection);
        });
        car(player).setup.build.clone()
    }

    /// The driven car repainted (as the paint shop does), in the paint shops' next paint.
    fn repaint(player: &mut App) -> crate::chassis::CarBuild {
        set_build(player, |build| {
            let paints = build.catalogue.shop_paints();
            build.paint = *paints.iter().find(|&&p| p != build.paint).unwrap();
        })
    }

    /// What the server has a player's car built as.
    fn servers_build(server: &mut App) -> crate::chassis::CarBuild {
        let mut peers = server.world_mut().query::<&super::server::Peer>();
        let peer = peers.single(server.world()).unwrap();
        peer.shadow.spec().unwrap().build.clone()
    }

    /// A car repainted at a paint shop shows the paint at once; the shop asks the server
    /// for it as works, which it does and says so, and the game's car stays so. Anywhere
    /// else the server refuses: the game's car is the server's again, and the reason is
    /// there to show.
    #[test]
    fn the_server_takes_a_car_changed_in_a_shop() {
        for at_paint_shop in [true, false] {
            let listener = LoopbackListener::default();
            let mut server = server(&listener);
            with_shop(
                &mut server,
                match at_paint_shop {
                    true => crate::shops::ShopKind::Paint,
                    false => crate::shops::ShopKind::Gas,
                },
            );
            let mut anna = driver(&listener, "Anna");
            run(&mut [&mut server, &mut anna], 60);
            let before = car(&mut anna).setup.build.clone();
            let build = repaint(&mut anna);
            assert_ne!(build.paint, before.paint, "shown at once");
            assert!(connection(&anna).waiting());
            run(&mut [&mut server, &mut anna], 10);
            let kept = if at_paint_shop { &build } else { &before };
            assert_eq!(servers_build(&mut server), *kept);
            assert_eq!(car(&mut anna).setup.build, *kept);
            let connection = connection(&anna);
            assert!(connection.your_car.is_none() && !connection.waiting());
            let why = connection.refused.as_ref().map(|(why, _)| why.as_str());
            assert_eq!(
                why,
                (!at_paint_shop).then_some("Paint is sprayed at paint shops")
            );
        }
    }

    /// A slider dragged at the alignment shop asks every frame: what's set shows at once
    /// and stays while the server's answers are on their way, but only one request is
    /// under way at a time, the next with each setting as it is by then. A change of the
    /// car's the server knows nothing of doesn't stay.
    #[test]
    fn settings_dragged_in_a_shop_are_asked_one_request_at_a_time() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        with_shop(&mut server, crate::shops::ShopKind::Alignment);
        // Over a link six frames long each way.
        let mut anna = driver_over(Slow::new(listener.connect(), 6), "Anna", Vec2::ZERO);
        run(&mut [&mut server, &mut anna], 120);
        let requests = |anna: &App| connection(anna).requests();
        let (before, was) = (requests(&anna), car(&mut anna).setup.build.clone());
        for frame in 0..30 {
            // From what's shown: the frame before's setting is still there.
            let build = set_build(&mut anna, |build| {
                build.camber[0] -= 0.005;
                build.toe[1] += 0.005;
            });
            run(&mut [&mut server, &mut anna], 1);
            assert_eq!(car(&mut anna).setup.build, build, "frame {frame}");
        }
        let asked = requests(&anna) - before;
        assert!((2..=4).contains(&asked), "{asked} requests in 30 frames");
        run(&mut [&mut server, &mut anna], 60);
        let build = car(&mut anna).setup.build.clone();
        assert!((build.camber[0] - (was.camber[0] - 0.15)).abs() < 1e-4);
        assert!((build.toe[1] - (was.toe[1] + 0.15)).abs() < 1e-4);
        assert_eq!(servers_build(&mut server), build);
        assert!(!connection(&anna).waiting());
        assert_eq!(connection(&anna).refused, None);
    }

    /// The ECU `id` fitted to a player's car at the workshop the test server has.
    fn fit_ecu(server: &mut App, player: &mut App, id: &str) {
        let catalogue = car(player).setup.build.catalogue.clone();
        let tree = car(player).setup.car.clone();
        let slot = crate::fitting::path_of(&catalogue, &tree, crate::items::Kind::Ecu).unwrap();
        let def = (catalogue.defs.iter())
            .position(|def| def.id == id)
            .unwrap() as u16;
        player
            .world_mut()
            .resource_mut::<Connection>()
            .work(vec![crate::fitting::Work::Fit {
                slots: vec![slot],
                supply: crate::fitting::Supply::Part {
                    def,
                    variant: 0,
                    paint: 0,
                },
            }]);
        run(&mut [server, player], 20);
        assert_eq!(car(player).setup.engine.parts.ecu_def().id, id);
    }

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
        let shop = crate::shops::Shop {
            kind: crate::shops::ShopKind::Car,
            name: "Workshop".to_string(),
            at: Vec2::ZERO,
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
            let mut peers = server.world_mut().query::<&super::server::Peer>();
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
            kind: crate::shops::ShopKind::Car,
            name: "Workshop".to_string(),
            at: Vec2::ZERO,
            sells: vec!["ecu.*".into()],
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
    }

    /// Runs until `done` or `frames` frames have gone.
    fn run_for(apps: &mut [&mut App], frames: usize, mut done: impl FnMut(&mut App) -> bool) {
        for _ in 0..frames {
            run(apps, 1);
            if done(apps[apps.len() - 1]) {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("not done in {frames} frames");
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
        run_for(&mut [server, player], 300, |p| {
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
        run_for(&mut [&mut server, &mut anna], 300, |anna| {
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
        run_for(&mut [&mut server, &mut back], 300, |back| {
            connection(back).logging.saved.is_empty()
        });
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let shop = crate::shops::Shop {
            kind: crate::shops::ShopKind::Engine,
            name: "Engines".to_string(),
            at: Vec2::ZERO,
            sells: vec!["pistons.*".into()],
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
        let mut anna = driver(&listener, "Anna");
        run(&mut [&mut server, &mut anna], 60);
        let was = car(&mut anna).setup.engine.parts.hardware();
        // Bored 0.75 mm over, with pistons to match.
        let catalogue = car(&mut anna).setup.build.catalogue.clone();
        let tree = car(&mut anna).setup.car.clone();
        let engine =
            crate::fitting::path_of(&catalogue, &tree, crate::items::Kind::LongBlock).unwrap();
        let pistons = (catalogue.defs.iter())
            .position(|def| def.id == "pistons.stock")
            .unwrap() as u16;
        anna.world_mut().resource_mut::<Connection>().work(vec![
            crate::fitting::Work::Rebore {
                at: engine.clone(),
                size: 3,
            },
            crate::fitting::Work::Fit {
                slots: vec![[engine.clone(), vec![0]].concat()],
                supply: crate::fitting::Supply::Part {
                    def: pistons,
                    variant: 3,
                    paint: 0,
                },
            },
        ]);
        run(&mut [&mut server, &mut anna], 10);
        // The car runs on as it was while the server bakes the new engine's maps.
        let pending = |server: &mut App| {
            let mut peers = server.world_mut().query::<&super::server::Peer>();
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
                .resource::<super::shadow::BakedMaps>()
                .packed(print)
                .is_some()
        );
        // Ben's game, driving the cars near it on itself (`remote`), hasn't got that
        // engine's maps: it asks the server for them too, carrying Anna's car on by dead
        // reckoning till they're here.
        crate::workshop::forget(&now);
        let mut ben = player(&listener, "Ben", 10.0);
        ben.insert_resource(remote::DrivenHere(remote::NEAREST));
        let driven = |ben: &App| ben.world().resource::<remote::Cost>().all.0;
        let mut frames = 0;
        while driven(&ben) == 0 {
            run(&mut [&mut server, &mut anna, &mut ben], 1);
            frames += 1;
            assert!(frames < 600, "Anna's car never driven on in Ben's game");
        }
        assert!(crate::workshop::at_hand(&now).is_some(), "the maps cached");
    }

    /// `app`'s car's engine with the intake cam advanced `degrees` (a trial at the dyno).
    fn cam_advanced(app: &mut App, degrees: f32) -> crate::physics::engine::parts::Parts {
        let mut parts = car(app).setup.engine.parts.clone();
        parts.intake_timing = degrees;
        parts
    }

    /// Trial bakes on `server` that a test finishes by hand (`finish_bake`): each one
    /// started, with what it bakes.
    fn bakes_by_hand(server: &mut App) -> Arc<Mutex<Vec<(EngineHardware, Baking)>>> {
        let started: Arc<Mutex<Vec<(EngineHardware, Baking)>>> = Arc::default();
        let start = started.clone();
        server.insert_resource(super::trials::Trials::with_start(Box::new(
            move |hardware| {
                let baking = Baking::default();
                start.lock().unwrap().push((hardware, baking.clone()));
                baking
            },
        )));
        started
    }

    /// A bake started by `bakes_by_hand` finished (with blank maps).
    fn finish_bake((hardware, baking): &(EngineHardware, Baking)) {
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
        let trials = |server: &App| server.world().resource::<super::trials::Trials>().running();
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
        let baked = server.world().resource::<super::shadow::BakedMaps>();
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
                .resource::<super::trials::Trials>()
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
        let mut peers = server.world_mut().query::<&super::server::Peer>();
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
    /// run. Leaving the room ends a run under way.
    #[test]
    fn a_dyno_run_is_the_servers() {
        use crate::dyno::DynoView;
        use crate::dyno::rollers::Stage;
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let shops = [
            (crate::shops::ShopKind::Car, Vec2::ZERO),
            (crate::shops::ShopKind::Dyno, Vec2::new(40.0, 0.0)),
        ];
        let shops = shops.map(|(kind, at)| crate::shops::Shop {
            kind,
            name: format!("{kind:?}"),
            at,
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
        let spot = super::shadow::Spot {
            at: Vec2::new(40.0, 0.0),
            yaw: 0.0,
            parked: true,
            hold: 0.0,
        };
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        peer.shadow.put(&terrain, spot);
        run(&mut [&mut server, &mut anna], 60);
        into_dyno(&mut anna);
        run(&mut [&mut server, &mut anna], 30);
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
        let mut peers = server.world_mut().query::<&super::server::Peer>();
        let peer = peers.single(server.world()).unwrap();
        let spec = peer.shadow.spec().unwrap();
        assert_eq!(spec.ecu.rev_limit, limit);
        // The copy showed the same run, and the driven car is the server's (which has
        // idled on since).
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
    }

    #[test]
    fn the_server_drives_a_players_car_as_they_do() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = driver(&listener, "Anna");
        // Anna drives off, steering this way and that, braking now and then, shifting up.
        for frame in 0..900 {
            let t = frame as f32 * FRAME as f32;
            let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
            wheel.throttle = Some(0.5 + 0.5 * (t * 0.8).sin());
            wheel.brake = Some((2.0 * ((t * 1.3).sin() - 0.8)).max(0.0));
            wheel.steer = Some(0.3 * (t * 0.6).sin());
            wheel.shift_up = frame == 200 || frame == 400;
            run(&mut [&mut server, &mut anna], 1);
        }
        // The server's states of Anna's car (since the last log) agree with hers to the bit.
        let prediction = anna.world().resource::<super::predict::Prediction>();
        let (corrected, compared) = prediction.corrections();
        println!("{corrected} of {compared} of the server's states corrected Anna's car");
        assert!(compared >= 20, "{compared} compared");
        assert_eq!(corrected, 0, "the server's copy went its own way");
        assert!(
            car(&mut anna).fuel.distance > 50.0,
            "Anna should have driven off"
        );
    }

    /// A player whose game drives their car, joined to the server behind `listener`.
    fn driver(listener: &LoopbackListener, name: &str) -> App {
        driver_at(listener, name, Vec2::ZERO)
    }

    /// The same, starting at `at` (map x, z), facing -z.
    fn driver_at(listener: &LoopbackListener, name: &str, at: Vec2) -> App {
        driver_over(listener.connect(), name, at)
    }

    /// The same, over `link`.
    fn driver_over(link: impl link::Link + 'static, name: &str, at: Vec2) -> App {
        // In first gear from the start.
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, at.x, at.y, 0.0);
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 1);
        let mut app = player_over(link, name, at, terrain);
        app.world_mut().resource_mut::<PutCar>().0 = Some(crate::snapshot::save(&car));
        app
    }

    /// A way to the server that takes `delay` frames each way (a frame of the player's
    /// game ends when it finds nothing more to receive).
    struct Slow {
        link: link::Loopback,
        delay: usize,
        frame: usize,
        incoming: std::collections::VecDeque<(usize, Vec<u8>)>,
        outgoing: std::collections::VecDeque<(usize, bool, Vec<u8>)>,
    }

    impl Slow {
        fn new(link: link::Loopback, delay: usize) -> Self {
            Self {
                link,
                delay,
                frame: 0,
                incoming: default(),
                outgoing: default(),
            }
        }
    }

    impl link::Link for Slow {
        fn send(&mut self, reliable: bool, message: Vec<u8>) {
            self.outgoing.push_back((self.frame, reliable, message));
        }

        fn receive(&mut self) -> Option<Vec<u8>> {
            let due = |sent: usize| sent + self.delay <= self.frame;
            while self.outgoing.front().is_some_and(|(sent, ..)| due(*sent)) {
                let (_, reliable, message) = self.outgoing.pop_front().unwrap();
                self.link.send(reliable, message);
            }
            while let Some(message) = self.link.receive() {
                self.incoming.push_back((self.frame, message));
            }
            if self.incoming.front().is_some_and(|(came, _)| due(*came)) {
                return self.incoming.pop_front().map(|(_, message)| message);
            }
            self.frame += 1;
            None
        }

        fn is_open(&self) -> bool {
            self.link.is_open()
        }

        fn close(&mut self) {
            self.link.close();
        }
    }

    /// Our car runs ahead of the server (by the way there and back, and a margin): the
    /// other cars are carried on to where the server has them when it drives our car's
    /// step, so that ours meets them here where it does there.
    #[test]
    fn other_cars_are_met_where_the_server_has_them_as_it_drives_our_step() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        // Anna's game is 100 ms from the server each way.
        let slow = Slow::new(listener.connect(), 6);
        let mut anna = driver_over(slow, "Anna", Vec2::new(-8.0, 0.0));
        let mut ben = driver(&listener, "Ben");
        run(&mut [&mut server, &mut anna, &mut ben], 240);
        ben.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(0.3);
        run(&mut [&mut server, &mut anna, &mut ben], 60);
        // Where Anna's game has Ben's car as of each of her steps, and where the server has
        // it as of each of hers it drives.
        let mut ours = Vec::new();
        let mut theirs = Vec::new();
        for _ in 0..90 {
            server.update();
            let mut peers = server.world_mut().query::<&super::server::Peer>();
            let peers: Vec<_> = peers.iter(server.world()).collect();
            let peer = |name: &str| {
                *peers
                    .iter()
                    .find(|peer| peer.name.as_deref() == Some(name))
                    .unwrap()
            };
            let ben_there = peer("Ben").shadow.car().unwrap().body.clone();
            theirs.push((
                peer("Anna").shadow.done(),
                ben_there.position,
                ben_there.velocity,
            ));
            anna.update();
            ben.update();
            let step = connection(&anna).last_step().unwrap();
            let mut remote = anna.world_mut().query::<(&RemoteCar, &Tag)>();
            let body = (remote.iter(anna.world()))
                .find(|(_, tag)| tag.0 == "Ben")
                .and_then(|(car, _)| car.body.clone())
                .expect("Ben's car in Anna's game");
            ours.push((step, body.position));
        }
        let speed = theirs.last().unwrap().2.length();
        assert!(speed > 5.0, "Ben drives at {speed} m/s");
        let mut farthest: f32 = 0.0;
        let mut compared = 0;
        for (step, at) in ours {
            // Ben's car on the server between the server's frames around Anna's step.
            let Some(w) = theirs.windows(2).find(|w| {
                let (a, b) = (w[0].0 as i64, w[1].0 as i64);
                a <= step as i64 && (step as i64) <= b && a < b
            }) else {
                continue;
            };
            let (a, b) = (&w[0], &w[1]);
            let t = (step - a.0) as f32 / (b.0 - a.0) as f32;
            farthest = farthest.max(a.1.lerp(b.1, t).distance(at));
            compared += 1;
        }
        println!("Ben at {speed:.1} m/s: Anna's game had his car up to {farthest:.3} m off");
        assert!(compared > 30, "{compared} steps compared");
        assert!(farthest < 0.15, "up to {farthest} m off");
    }

    /// Anna, 100 ms from the server, drives into the back of Ben's car, driving on ahead
    /// more slowly: her game feels the knock in the step it comes on the server, within a
    /// few steps.
    #[test]
    fn a_car_rear_ended_is_met_in_the_same_step_here_and_on_the_server() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let slow = Slow::new(listener.connect(), 6);
        let mut anna = driver_over(slow, "Anna", Vec2::new(0.0, 16.0));
        let mut ben = driver(&listener, "Ben");
        run(&mut [&mut server, &mut anna, &mut ben], 240);
        let throttle = |app: &mut App, throttle: f32| {
            app.world_mut()
                .resource_mut::<crate::input::WheelInput>()
                .throttle = Some(throttle);
        };
        throttle(&mut ben, 0.15);
        throttle(&mut anna, 1.0);
        car(&mut anna).knocks = 0.0;
        let (mut here, mut there) = (None, None);
        for _ in 0..600 {
            server.update();
            if there.is_none() {
                let mut peers = server.world_mut().query::<&super::server::Peer>();
                let peers: Vec<_> = peers.iter(server.world()).collect();
                let car = |name: &str| {
                    (peers.iter())
                        .find(|peer| peer.name.as_deref() == Some(name))
                        .and_then(|peer| peer.shadow.car())
                        .unwrap()
                };
                let hull = |car: &Car| car.setup.hull.placed(car.body.position, car.body.rotation);
                if hull(car("Anna")).contact(&hull(car("Ben"))).is_some() {
                    let anna = peers.iter().find(|p| p.name.as_deref() == Some("Anna"));
                    there = Some(anna.unwrap().shadow.done());
                }
            }
            anna.update();
            ben.update();
            if here.is_none() && car(&mut anna).knocks > 0.0 {
                here = connection(&anna).last_step();
            }
            if here.is_some() && there.is_some() {
                break;
            }
        }
        let (here, there) = (
            here.expect("no knock here"),
            there.expect("none on the server"),
        );
        let apart = here as i64 - there as i64;
        println!("Anna's car met Ben's in step {here} in her game, {there} on the server");
        assert!(apart.abs() <= 4, "{apart} steps apart");
    }

    #[test]
    fn the_server_is_in_charge_of_a_players_car() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = driver(&listener, "Anna");
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(0.4);
        run(&mut [&mut server, &mut anna], 300);
        let (corrected, compared) = (anna.world())
            .resource::<super::predict::Prediction>()
            .corrections();
        assert!(compared > 10, "{compared} of the server's states compared");
        assert_eq!(corrected, 0, "driven alike, the server agrees");
        // Something only the server knew of shoves her car sideways.
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        let shoved = peer.shadow.car_mut().expect("the server's car");
        shoved.body.velocity += shoved.body.rotation * Vec3::new(3.0, 0.0, 0.0);
        let corrections = |anna: &App| {
            (anna.world())
                .resource::<super::predict::Prediction>()
                .corrections()
        };
        run(&mut [&mut server, &mut anna], 30);
        let (corrected, compared) = corrections(&anna);
        assert!(corrected > 0, "her game should take up the server's word");
        // From then on they agree again.
        run(&mut [&mut server, &mut anna], 60);
        let (again, more) = corrections(&anna);
        assert_eq!(again, corrected, "corrected again and again");
        assert!(
            more > compared + 3,
            "the server's states should keep coming"
        );
    }

    /// What R does for `player` (their game), as the server has it.
    fn rule(server: &App, player: &App) -> crate::car::ResetRule {
        let name = connection(player).name.clone();
        let world = server.world();
        let mut peers = world.try_query::<&super::server::Peer>().unwrap();
        (peers.iter(world))
            .find(|peer| peer.name.as_deref() == Some(name.as_str()))
            .map(|peer| peer.shadow.rule)
            .expect("the player on the server")
    }

    /// Anna's car on the server, as it drives it.
    fn on_server(server: &mut App, name: &str) -> Option<Vec3> {
        let mut peers = server.world_mut().query::<&super::server::Peer>();
        (peers.iter(server.world()))
            .find(|peer| peer.name.as_deref() == Some(name))
            .and_then(|peer| Some(peer.shadow.car()?.body.position))
    }

    #[test]
    fn a_players_game_cant_move_their_car_but_the_server_can() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = driver(&listener, "Anna");
        run(&mut [&mut server, &mut anna], 120);
        let start = on_server(&mut server, "Anna").expect("Anna's car on the server");
        // Her game puts her car 50 m on: refused, and her game takes up the server's word.
        car(&mut anna).body.position.x += 50.0;
        run(&mut [&mut server, &mut anna], 60);
        let there = on_server(&mut server, "Anna").unwrap();
        assert!(there.distance(start) < 1.0, "moved to {there}");
        let ours = car(&mut anna).body.position;
        assert!(ours.distance(start) < 1.0, "her game kept it at {ours}");
        // The server moves it 30 m to the side: her game takes that up.
        let terrain = Terrain::flat();
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        let spot = super::shadow::Spot {
            at: Vec2::new(30.0, 0.0),
            yaw: 0.0,
            parked: true,
            hold: 0.0,
        };
        peer.shadow.put(&terrain, spot);
        run(&mut [&mut server, &mut anna], 30);
        let ours = car(&mut anna).body.position.xz();
        assert!(
            ours.distance(Vec2::new(30.0, 0.0)) < 0.5,
            "her car is at {ours}"
        );
        // And stays there, as the server has it.
        run(&mut [&mut server, &mut anna], 60);
        let there = on_server(&mut server, "Anna").unwrap().xz();
        assert!(
            there.distance(Vec2::new(30.0, 0.0)) < 0.5,
            "on the server at {there}"
        );
        let (corrected, compared) = (anna.world())
            .resource::<super::predict::Prediction>()
            .corrections();
        assert!(compared > 3);
        // Put back, held for 2 s: floored, she stays put until then, as predicted.
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        let spot = super::shadow::Spot {
            at: Vec2::ZERO,
            yaw: 0.0,
            parked: false,
            hold: 2.0,
        };
        peer.shadow.put(&terrain, spot);
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(1.0);
        run(&mut [&mut server, &mut anna], 30);
        let shift = |anna: &mut App, on: bool| {
            anna.world_mut()
                .resource_mut::<crate::input::WheelInput>()
                .shift_up = on;
        };
        shift(&mut anna, true);
        run(&mut [&mut server, &mut anna], 1);
        shift(&mut anna, false);
        run(&mut [&mut server, &mut anna], 59);
        let ours = car(&mut anna).body.position.xz();
        assert!(ours.length() < 0.3, "held, yet at {ours}");
        assert!(car(&mut anna).hold > 0.0);
        run(&mut [&mut server, &mut anna], 90);
        let ours = car(&mut anna).body.position.xz();
        assert!(ours.length() > 1.0, "still at {ours}");
        let (again, _) = (anna.world())
            .resource::<super::predict::Prediction>()
            .corrections();
        assert_eq!(again, corrected, "the hold predicted");
    }

    #[test]
    fn the_server_puts_a_car_whose_simulation_blew_up_back() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = driver(&listener, "Anna");
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(0.4);
        run(&mut [&mut server, &mut anna], 240);
        let was = on_server(&mut server, "Anna").expect("Anna's car on the server");
        let moves = (anna.world().resource::<super::predict::Prediction>()).moves();
        // The server's car blows up.
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        let theirs = peer.shadow.car_mut().expect("the server's car");
        theirs.body.velocity = Vec3::NAN;
        theirs.body.position.y = f32::NAN;
        run(&mut [&mut server, &mut anna], 2);
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        let theirs = peer.shadow.car_mut().expect("the server's car");
        assert!(
            crate::snapshot::sound(theirs, &mut Vec::new()),
            "still blown up"
        );
        let there = theirs.body.position;
        assert!(there.distance(was) < 1.0, "put at {there}, it was at {was}");
        // Her game takes the move up and drives on with the server.
        run(&mut [&mut server, &mut anna], 30);
        let prediction = anna.world().resource::<super::predict::Prediction>();
        assert_eq!(prediction.moves(), moves + 1, "the move taken up");
        let (ours, theirs) = (
            car(&mut anna).body.position,
            on_server(&mut server, "Anna").unwrap(),
        );
        assert!(ours.distance(theirs) < 1.0, "at {ours}, {theirs} there");
        // Her game's own car blowing up is put right by the server's next state.
        car(&mut anna).body.velocity = Vec3::NAN;
        run(&mut [&mut server, &mut anna], 30);
        let ours = car(&mut anna).body.position;
        let theirs = on_server(&mut server, "Anna").unwrap();
        assert!(ours.distance(theirs) < 1.0, "at {ours}, {theirs} there");
    }

    /// Anna stands with the parking brake on (at a shop, if `at_shop`); Ben comes from
    /// behind, flat out: how far Anna's car was pushed on the server, how far in her game,
    /// and how far Ben got past where she stood (m).
    fn ben_drives_into_anna(at_shop: bool) -> (f32, f32, f32) {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        if at_shop {
            let shop = crate::shops::Shop {
                kind: crate::shops::ShopKind::Gas,
                name: "Pump".to_string(),
                at: Vec2::ZERO,
                sells: Vec::new(),
            };
            let with = server.world_mut().remove_resource::<Server>().unwrap();
            server.insert_resource(with.with_shops(vec![shop]));
        }
        let mut anna = driver(&listener, "Anna");
        let mut ben = driver_at(&listener, "Ben", Vec2::new(0.3, 14.0));
        ben.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(1.0);
        run(&mut [&mut server, &mut anna, &mut ben], 60);
        let before = on_server(&mut server, "Anna").expect("Anna's car on the server");
        run(&mut [&mut server, &mut anna, &mut ben], 240);
        let after = on_server(&mut server, "Anna").expect("Anna's car on the server");
        let ben_at = on_server(&mut server, "Ben").expect("Ben's car on the server");
        (
            before.z - after.z,
            before.z - car(&mut anna).body.position.z,
            before.z - ben_at.z,
        )
    }

    /// Anna pumps at the game's pump with 10 L in her car's tank on the server (stopped at
    /// a gas station's marker if `at_gas`), for five seconds and what it takes for the
    /// answers: how much the pump says it let through, what's in the tank as the pump
    /// shows it, in her game's car and on the server. Her game fills nothing itself, and
    /// the tank the pump shows goes up with the pump, without a jump when a fill lands.
    fn anna_fills_up(at_gas: bool) -> [f32; 3] {
        use crate::gas::Station;
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        if at_gas {
            with_shop(&mut server, crate::shops::ShopKind::Gas);
        }
        // Three frames from the server each way.
        let mut anna = driver_over(Slow::new(listener.connect(), 3), "Anna", Vec2::ZERO);
        anna.init_resource::<Station>()
            .add_systems(Update, (crate::gas::fill, crate::gas::tell_server).chain());
        run(&mut [&mut server, &mut anna], 120);
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        let theirs = peer.shadow.car_mut().expect("Anna's car on the server");
        theirs.fuel = crate::physics::fuel::Fuel::new(10.0);
        theirs.load_fuel();
        run(&mut [&mut server, &mut anna], 60);
        anna.world_mut().resource_mut::<crate::car::Away>().0 = true;
        run(&mut [&mut server, &mut anna], 30);
        let in_tank = car(&mut anna).fuel.litres();
        assert!((in_tank - 10.0).abs() < 0.05, "{in_tank} L");
        anna.insert_resource(Station::pumping_at(in_tank));
        let mut shown = in_tank;
        for frame in 0..420 {
            if frame == 300 {
                let pumping = anna.world().resource::<Station>().state().0;
                assert_eq!(pumping, at_gas, "pumping after 5 s");
                *anna.world_mut().resource_mut::<Station>() = Station::default();
            }
            run(&mut [&mut server, &mut anna], 1);
            if frame < 300 {
                let (_, _, now) = anna.world().resource::<Station>().state();
                let rose = now - shown;
                let smooth = (-1e-3..0.02).contains(&rose);
                assert!(smooth || !at_gas, "{rose} L in frame {frame}");
                shown = now;
            }
        }
        let mut peers = server.world_mut().query::<&super::server::Peer>();
        let on_server = (peers.single(server.world()).ok())
            .and_then(|peer| Some(peer.shadow.car()?.fuel.litres()))
            .unwrap();
        [shown, car(&mut anna).fuel.litres(), on_server]
    }

    #[test]
    fn a_car_is_only_filled_up_at_a_gas_station_by_the_server() {
        let [shown, ours, theirs] = anna_fills_up(false);
        assert!(
            shown < 10.5 && ours < 10.5 && theirs < 10.5,
            "filled to {ours} L, {theirs} L on the server, {shown} L shown"
        );
        let [shown, ours, theirs] = anna_fills_up(true);
        assert!(
            (shown - 15.0).abs() < 0.1 && (ours - 15.0).abs() < 0.1 && (theirs - 15.0).abs() < 0.1,
            "filled to {ours} L, {theirs} L on the server, {shown} L shown"
        );
    }

    #[test]
    fn players_cars_meet_on_the_server() {
        let (pushed, ahead, _) = ben_drives_into_anna(false);
        println!("Ben pushed Anna's car {pushed:.2} m on the server");
        assert!(pushed > 0.5, "{pushed} m");
        // Her game took up the server's word.
        assert!(ahead > 0.5, "her car moved {ahead} m in her game");
    }

    #[test]
    fn a_car_stopped_at_a_shop_is_a_ghost_by_the_servers_word() {
        let (pushed, ahead, past) = ben_drives_into_anna(true);
        assert!(pushed.abs() < 0.1, "pushed {pushed} m on the server");
        assert!(ahead.abs() < 0.1, "pushed {ahead} m in her game");
        assert!(past > 5.0, "Ben only got {past} m past her");
    }

    #[test]
    fn players_near_each_other_see_each_other() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = player(&listener, "Anna", 0.0);
        let mut ben = player(&listener, "Ben", 100.0);
        run(&mut [&mut server, &mut anna, &mut ben], 60);
        assert!(matches!(connection(&anna).status, Status::Joined { .. }));
        assert_eq!(
            connection(&anna).players.values().collect::<Vec<_>>(),
            ["Ben"]
        );
        assert_eq!(
            connection(&ben).players.values().collect::<Vec<_>>(),
            ["Anna"]
        );
        // Ben drives off along x at 10 m/s.
        for _ in 0..60 {
            teleport(&mut ben, |car| {
                car.body.velocity = Vec3::new(10.0, 0.0, 0.0);
                car.body.position.x += 10.0 * FRAME as f32;
            });
            run(&mut [&mut server, &mut anna, &mut ben], 1);
        }
        let ben_at = car(&mut ben).body.position;
        let seen = remote(&mut anna);
        assert_eq!(seen.len(), 1);
        let (_, at, looks, tag) = &seen[0];
        assert_eq!(looks.as_ref(), Some(&Looks::of(&car(&mut ben).setup)));
        assert_eq!(tag.as_deref(), Some("Ben"), "his car shows his name");
        // Predicted to where he is by now, short only of the frame or two on the way.
        let behind = ben_at.x - at.x;
        println!("Anna sees Ben {behind:.2} m behind where he is");
        // (His moves reach the server a frame after his game made them.)
        assert!((-0.1..0.8).contains(&behind), "{behind}");
        assert_eq!(remote(&mut ben).len(), 1);
    }

    #[test]
    fn the_server_rescues_a_players_car_while_their_game_looks_on() {
        use crate::car::{ServerDriven, Spectating};
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = driver(&listener, "Anna");
        let mut ben = player(&listener, "Ben", 30.0);
        run(&mut [&mut server, &mut anna, &mut ben], 60);
        let heli = |app: &mut App, id: Option<protocol::CarId>| {
            (app.world_mut().query::<&RemoteCar>())
                .iter(app.world())
                .find(|car| id.is_none_or(|id| car.id == id))
                .and_then(|car| car.latest()?.heli)
        };
        assert_eq!(heli(&mut ben, None), None);
        // Whether the car is scripted (shown as it went, never guessed ahead) as `app`
        // has it.
        let scripted = |app: &mut App, id: Option<protocol::CarId>| {
            (app.world_mut().query::<&RemoteCar>())
                .iter(app.world())
                .find(|car| id.is_none_or(|id| car.id == id))
                .is_some_and(|car| car.latest().is_some_and(|state| state.scripted))
        };
        assert!(!scripted(&mut ben, None));
        let start = car(&mut anna).body.position;
        // Anna presses R: the server has her car from then on.
        let press = |anna: &mut App, on: bool| {
            anna.world_mut()
                .resource_mut::<crate::input::WheelInput>()
                .reset = on;
        };
        press(&mut anna, true);
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        press(&mut anna, false);
        run(&mut [&mut server, &mut anna, &mut ben], 30);
        let notice = anna.world().resource::<Spectating>().0.clone();
        assert!(notice.is_some_and(|n| n.contains("rescued")));
        let driven = |anna: &mut App| {
            (anna
                .world_mut()
                .query_filtered::<(), (With<Car>, With<ServerDriven>)>())
            .iter(anna.world())
            .count()
        };
        assert_eq!(driven(&mut anna), 1, "her game doesn't drive it");
        // She sees her car and the helicopter as the server sends them, as Ben does.
        let ours = connection(&anna).car;
        run(&mut [&mut server, &mut anna, &mut ben], 120);
        let hers = heli(&mut anna, ours).expect("Anna doesn't see her helicopter");
        let his = heli(&mut ben, None).expect("Ben doesn't see it");
        assert!(hers.position.distance(his.position) < 5.0);
        assert!(scripted(&mut anna, ours) && scripted(&mut ben, None));
        // Carried up, her car with it.
        let mut highest = f32::NEG_INFINITY;
        for _ in 0..600 {
            run(&mut [&mut server, &mut anna, &mut ben], 1);
            highest = highest.max(car(&mut anna).body.position.y);
        }
        assert!(highest > start.y + 5.0, "only lifted to {highest}");
        // Set down: hers again, where the server put it, and she drives on from there
        // as the server does.
        run(&mut [&mut server, &mut anna, &mut ben], 600);
        assert_eq!(anna.world().resource::<Spectating>().0, None);
        assert_eq!(driven(&mut anna), 0);
        let there = on_server(&mut server, "Anna").unwrap();
        assert!(car(&mut anna).body.position.distance(there) < 0.5);
        let corrections = |anna: &App| {
            (anna.world())
                .resource::<super::predict::Prediction>()
                .corrections()
        };
        let (before, _) = corrections(&anna);
        run(&mut [&mut server, &mut anna, &mut ben], 120);
        let (after, compared) = corrections(&anna);
        assert!(compared > 5);
        assert_eq!(after, before, "corrected after being given it back");
        assert_eq!(heli(&mut ben, None), None, "flown off");
        assert!(!scripted(&mut ben, None), "driven again");
    }

    /// While the rescue carries our car, it's drawn in one place a frame: the server's
    /// copy (the remote car of our number) shown, ours hidden and following it, the
    /// camera placed on where the car's drawn that frame (`car::Placed`), and the car on
    /// its way, never back and forth. (The camera ran before or after `spectate` as the
    /// executor had it, a frame's travel behind on some frames and not on others: the car
    /// seemed to be in two places.) On the game's own (multi-threaded) executor, carried
    /// from 60 m off a road on Gerach, at frame rates that are, and aren't, a share of the
    /// steps' (120 Hz).
    #[test]
    fn a_carried_car_is_drawn_in_one_place_with_the_camera_on_it() {
        for rate in [60.0, 144.0, 45.0] {
            carried_at(rate);
        }
    }

    /// The above, the game drawing `rate` frames a second (the server 60).
    fn carried_at(rate: f64) {
        use crate::camera::ChaseCamera;
        use crate::car::Spectating;
        /// Where our car was when the camera followed it, each frame.
        #[derive(Resource, Default)]
        struct Followed(Option<Vec3>);
        fn note(cars: Query<(&Car, &Transform)>, mut followed: ResMut<Followed>) {
            followed.0 = cars.single().ok().map(|(_, at)| at.translation);
        }
        let terrain = Terrain::baked();
        let (spawn, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        let at = spawn + 60.0 * Vec2::new(yaw.cos(), -yaw.sin());
        let listener = LoopbackListener::default();
        let mut server = app_on(terrain.clone());
        let mut host = Server::new(listener.clone()).with_spawn(Spawn { at, heading: None });
        host.trust_placements = true;
        server.add_plugins(ServerPlugin).insert_resource(host);
        let mut anna = player_over(listener.connect(), "Anna", at, terrain);
        anna.add_plugins(crate::camera::CameraPlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / rate,
            )))
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseScroll>()
            .init_resource::<Followed>()
            .add_systems(Update, note.after(crate::camera::follow));
        anna.world_mut().spawn((
            ChaseCamera::default(),
            Transform::default(),
            Projection::default(),
        ));
        // A frame of hers, and the server's frames up to then.
        let (mut hers, mut its) = (0.0, 0.0);
        let mut frame = |server: &mut App, anna: &mut App| {
            hers += 1.0 / rate;
            while its < hers {
                its += FRAME;
                run(&mut [&mut *server], 1);
            }
            anna.update();
        };
        for _ in 0..rate as usize {
            frame(&mut server, &mut anna);
        }
        let press = |anna: &mut App, on: bool| {
            anna.world_mut()
                .resource_mut::<crate::input::WheelInput>()
                .reset = on;
        };
        press(&mut anna, true);
        frame(&mut server, &mut anna);
        press(&mut anna, false);
        let ours = connection(&anna).car.expect("a car");
        // Each frame while carried: where the car's drawn, where the camera followed it,
        // whether ours is hidden.
        let mut rows: Vec<(Vec3, Vec3, bool)> = Vec::new();
        for _ in 0..40 * rate as usize {
            frame(&mut server, &mut anna);
            if anna.world().resource::<Spectating>().0.is_none() {
                if rows.is_empty() {
                    continue;
                }
                break;
            }
            let world = anna.world_mut();
            let shown = (world.query::<(&RemoteCar, &Transform, Option<&Visibility>)>())
                .iter(world)
                .filter(|(car, ..)| car.id == ours)
                .filter(|(.., shown)| *shown != Some(&Visibility::Hidden))
                .map(|(_, at, _)| at.translation)
                .collect::<Vec<_>>();
            let hidden = (world.query::<(&Car, Option<&Visibility>)>())
                .iter(world)
                .all(|(_, shown)| shown == Some(&Visibility::Hidden));
            let followed = world.resource::<Followed>().0.expect("followed nothing");
            if let [drawn] = shown[..] {
                rows.push((drawn, followed, hidden));
            }
        }
        assert!(
            rows.len() as f64 > 5.0 * rate,
            "carried {} frames",
            rows.len()
        );
        let fastest = (rows.windows(2))
            .map(|w| w[1].0.distance(w[0].0))
            .fold(0.0, f32::max);
        println!(
            "At {rate} Hz: {} frames carried, at most {fastest:.3} m a frame",
            rows.len()
        );
        let mut moved = 0.0;
        for (i, &(drawn, followed, hidden)) in rows.iter().enumerate() {
            let lag = followed.distance(drawn);
            if i > 0 {
                moved = drawn.distance(rows[i - 1].0);
            }
            if lag > 0.01 {
                println!("{i:4} moved {moved:.3} m, the camera followed {lag:.3} m off");
            }
            assert!(hidden, "frame {i}: our own car shown too");
        }
        let off = (rows.iter()).filter(|(drawn, followed, _)| followed.distance(*drawn) > 0.01);
        assert_eq!(off.count(), 0, "frames the camera followed elsewhere");
        // Drawn on its way, never back and forth.
        for (i, w) in rows.windows(3).enumerate() {
            let (a, b) = (w[1].0 - w[0].0, w[2].0 - w[1].0);
            if a.length() > 0.01 && b.length() > 0.01 {
                assert!(a.dot(b) > 0.0, "frame {i}: moved {a}, then {b}");
            }
        }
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

    /// A server on the tiny map `file` (`Terrain::tiny_file`), sending it in pieces of
    /// `piece` bytes.
    fn map_server(listener: &LoopbackListener, file: Vec<u8>, piece: u32) -> App {
        let mut app = app_on(Terrain::parse(&file).unwrap());
        let mut server = Server::new(listener.clone())
            .with_spawn(Spawn {
                at: Vec2::ZERO,
                heading: None,
            })
            .with_map_file(file)
            .with_map_piece(piece);
        server.trust_placements = true;
        app.add_plugins(ServerPlugin).insert_resource(server);
        app
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// An empty map cache folder of a test's own.
    fn map_cache(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("car-sim-maps-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A player on the flat test ground (not the server's map), finding maps only in
    /// `cache`.
    fn player_elsewhere(listener: &LoopbackListener, cache: &std::path::Path) -> App {
        let mut app = player(listener, "Anna", 0.0);
        app.insert_resource(map_file::MapSources {
            built_in: false,
            cache: Some(cache.to_path_buf()),
        });
        app
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Runs until `done` or a few seconds have passed (reading and caching maps runs on
    /// threads, in real time).
    fn run_until(apps: &mut [&mut App], mut done: impl FnMut(&mut App) -> bool) {
        let start = std::time::Instant::now();
        while !done(&mut *apps[apps.len() - 1]) {
            let last = apps[apps.len() - 1].world();
            if let Some(connection) = last.get_resource::<Connection>()
                && let Status::Lost(why) | Status::Refused(why) = &connection.status
            {
                panic!("gave up joining: {why}");
            }
            assert!(start.elapsed().as_secs() < 20, "took too long");
            run(apps, 1);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn joined(app: &mut App) -> bool {
        matches!(connection(app).status, Status::Joined { .. })
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A player on another map gets the server's in pieces, caches it, switches to it and
    /// joins on it, and gets a car there.
    #[test]
    fn a_player_downloads_the_servers_map_and_joins_on_it() {
        let listener = LoopbackListener::default();
        let file = Terrain::tiny_file(0);
        let mut server = map_server(&listener, file.clone(), 8);
        let cache = map_cache("download");
        let mut anna = player_elsewhere(&listener, &cache);
        let mut saw_progress = false;
        run_until(&mut [&mut server, &mut anna], |anna| {
            saw_progress |= matches!(
                connection(anna).map_progress(),
                Some(map_file::Progress::Downloading { .. })
            );
            joined(anna)
        });
        let print = crate::terrain::fingerprint(&file);
        assert!(saw_progress);
        assert_eq!(anna.world().resource::<Terrain>().fingerprint, print);
        assert_eq!(connection(&anna).map_downloaded(), file.len());
        assert!(
            file.len() > 8 * 2 * map_file::WINDOW as usize,
            "{}",
            file.len()
        );
        assert_eq!(map_file::cache::find(&cache, print), Some(file));
        run(&mut [&mut server, &mut anna], 30);
        assert!(car(&mut anna).body.position.xz().length() < 10.0);
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A player on another map joining a server on the built-in one (playing alone after
    /// a server on another map) loads the built-in map without a download.
    #[test]
    fn the_built_in_map_isnt_downloaded() {
        let listener = LoopbackListener::default();
        let file = Terrain::built_in();
        let mut server = app_on(Terrain::baked());
        let gerach = Server::new(listener.clone()).with_map_file(file.clone());
        server.add_plugins(ServerPlugin).insert_resource(gerach);
        let cache = map_cache("built-in");
        let mut anna = player_elsewhere(&listener, &cache);
        anna.insert_resource(map_file::MapSources {
            built_in: true,
            cache: Some(cache.clone()),
        });
        run_until(&mut [&mut server, &mut anna], joined);
        let print = crate::terrain::fingerprint(&file);
        assert_eq!(anna.world().resource::<Terrain>().fingerprint, print);
        assert_eq!(connection(&anna).map_downloaded(), 0);
        assert!(!cache.exists());
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A player with the server's map cached joins without downloading it.
    #[test]
    fn a_cached_map_isnt_downloaded() {
        let listener = LoopbackListener::default();
        let file = Terrain::tiny_file(0);
        let mut server = map_server(&listener, file.clone(), 100);
        let cache = map_cache("cached");
        let print = crate::terrain::fingerprint(&file);
        map_file::cache::keep(&cache, print, &file).unwrap();
        let mut anna = player_elsewhere(&listener, &cache);
        run_until(&mut [&mut server, &mut anna], joined);
        assert_eq!(anna.world().resource::<Terrain>().fingerprint, print);
        assert_eq!(connection(&anna).map_downloaded(), 0);
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A cached map that's whole (its fingerprint the server's) but can't be read ends
    /// the join saying so, and is deleted.
    #[test]
    fn an_unreadable_cached_map_is_deleted() {
        let listener = LoopbackListener::default();
        let mut file = Terrain::tiny_file(0);
        file.truncate(file.len() / 2);
        let print = crate::terrain::fingerprint(&file);
        let mut terrain = Terrain::parse(&Terrain::tiny_file(0)).unwrap();
        terrain.fingerprint = print;
        let mut server = app_on(terrain);
        let with = Server::new(listener.clone()).with_map_file(file.clone());
        server.add_plugins(ServerPlugin).insert_resource(with);
        let cache = map_cache("unreadable");
        map_file::cache::keep(&cache, print, &file).unwrap();
        let mut anna = player_elsewhere(&listener, &cache);
        run_until(&mut [&mut server, &mut anna], |anna| {
            connection(anna).status != Status::Joining
        });
        let Status::Lost(why) = &connection(&anna).status else {
            panic!("{:?}", connection(&anna).status);
        };
        assert!(
            why.starts_with("The server's map couldn't be read: "),
            "{why}"
        );
        assert_eq!(connection(&anna).map_downloaded(), 0);
        assert!(!map_file::cache::path(&cache, print).exists());
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A map that came damaged (not what the server said it has) ends the join, and
    /// nothing's cached; nor is half a download given up (Cancel).
    #[test]
    fn a_damaged_or_unfinished_map_isnt_taken() {
        let listener = LoopbackListener::default();
        let mut server = map_server(&listener, Terrain::tiny_file(0), 100);
        // The file sent isn't the map the server runs.
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_map_file(Terrain::tiny_file(1)));
        let cache = map_cache("damaged");
        let mut anna = player_elsewhere(&listener, &cache);
        run_until(&mut [&mut server, &mut anna], |anna| {
            connection(anna).status != Status::Joining
        });
        assert_eq!(
            connection(&anna).status,
            Status::Lost(map_file::DAMAGED.into())
        );
        assert_eq!(anna.world().resource::<Terrain>().fingerprint, 0);
        assert!(std::fs::read_dir(&cache).map_or(true, |mut dir| dir.next().is_none()));

        // Given up after the first pieces (a byte each: far from the whole by then).
        let mut server = map_server(&listener, Terrain::tiny_file(0), 1);
        let mut ben = player_elsewhere(&listener, &cache);
        run_until(&mut [&mut server, &mut ben], |ben| {
            connection(ben).map_downloaded() > 0
        });
        ben.world_mut().remove_resource::<Connection>();
        run(&mut [&mut server, &mut ben], 30);
        assert_eq!(ben.world().resource::<Terrain>().fingerprint, 0);
        assert!(std::fs::read_dir(&cache).map_or(true, |mut dir| dir.next().is_none()));
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Downloads a map file of 16 MiB in `PIECE`s from a server updated 60 times a second
    /// to a game updated `rate` times a second, and says how fast it came (bytes a
    /// second). The file has the fingerprint of the server's map but isn't one: the game
    /// gives up joining, saying it couldn't read it, and caches nothing.
    fn download_rate(rate: u32) -> f64 {
        let listener = LoopbackListener::default();
        let mut seed = rate;
        let file: Vec<u8> = (0..16 << 20)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect();
        let mut terrain = Terrain::parse(&Terrain::tiny_file(0)).unwrap();
        terrain.fingerprint = crate::terrain::fingerprint(&file);
        let mut server = app_on(terrain);
        let spawn = Spawn {
            at: Vec2::ZERO,
            heading: None,
        };
        let with = Server::new(listener.clone()).with_spawn(spawn);
        (server.add_plugins(ServerPlugin)).insert_resource(with.with_map_file(file.clone()));
        let cache = map_cache(&format!("rate-{rate}"));
        let mut anna = player_elsewhere(&listener, &cache);
        let frame = Duration::from_secs_f64(1.0 / f64::from(rate));
        anna.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
        let (mut ticks, mut started, mut done) = (0, None, None);
        while connection(&anna).status == Status::Joining {
            assert!(ticks < 60 * 60, "took too long");
            for _ in 0..60 / rate {
                run(&mut [&mut server], 1);
                ticks += 1;
            }
            run(&mut [&mut anna], 1);
            let progress = connection(&anna).map_progress();
            if matches!(progress, Some(map_file::Progress::Downloading { .. })) {
                started.get_or_insert(ticks);
            }
            if connection(&anna).map_downloaded() == file.len() {
                done.get_or_insert(ticks);
            }
        }
        let Status::Lost(why) = &connection(&anna).status else {
            panic!("{:?}", connection(&anna).status);
        };
        assert!(
            why.starts_with("The server's map couldn't be read: "),
            "{why}"
        );
        assert!(std::fs::read_dir(&cache).map_or(true, |mut dir| dir.next().is_none()));
        let seconds = f64::from(done.unwrap() - started.unwrap()) / 60.0;
        file.len() as f64 / seconds
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A game at a few frames a second (a big map shown, or loading) still gets the
    /// server's map about as fast as the server sends it: it keeps enough pieces asked
    /// for to last the server until its next frame.
    #[test]
    fn a_map_downloads_at_the_servers_rate_at_a_few_frames_a_second() {
        for rate in [5, 2] {
            let speed = download_rate(rate);
            println!(
                "{rate} frames a second: {:.2} MiB/s",
                speed / (1 << 20) as f64
            );
            // (Measured to the frame it was seen whole in.)
            assert!(speed > 0.85 * map_file::RATE, "{rate} Hz: {speed}");
        }
    }

    /// A server keeping accounts in a database of its own (a file, so the test can make
    /// an account first): its path, and the server.
    #[cfg(not(target_arch = "wasm32"))]
    fn server_with_accounts(
        listener: &LoopbackListener,
        guests: bool,
    ) -> (std::path::PathBuf, App) {
        let file = std::env::temp_dir().join(format!(
            "car-sim-test-{}-{}.db",
            std::process::id(),
            crate::db::instance_name()
        ));
        let url = format!("sqlite://{}", file.display());
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let store = crate::db::Store::open(&url).await.unwrap();
                store.add_user("Anna", "secret").await.unwrap();
                store.add_user("Ben", "secret").await.unwrap();
            });
        let accounts = accounts::Accounts::open(&url, guests).unwrap();
        let mut app = server(listener);
        let with = app.world_mut().remove_resource::<Server>().unwrap();
        app.insert_resource(with.with_accounts(accounts));
        (file, app)
    }

    /// A player logging in as `name` with `password` (no car of their own until the
    /// server gives one), who drives.
    #[cfg(not(target_arch = "wasm32"))]
    fn account_driver(listener: &LoopbackListener, name: &str, password: &str) -> App {
        let terrain = Terrain::flat();
        let car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
        let connection = Connection::login(listener.connect(), name, password, &terrain);
        let mut app = app_on(terrain);
        app.add_systems(Update, (crate::looks::show_cars, put_car))
            .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
            .init_resource::<crate::input::WheelInput>()
            .insert_resource(PutCar(None))
            .insert_resource(connection);
        app.world_mut().spawn((
            Transform::default(),
            Looks::of(&car.setup),
            Motion::of(&car),
            car,
        ));
        app
    }

    /// Runs until the player's joined or refused (the database answers on a thread of
    /// its own), then a while longer.
    #[cfg(not(target_arch = "wasm32"))]
    fn log_in(server: &mut App, player: &mut App) -> Status {
        for _ in 0..500 {
            run(&mut [&mut *server, &mut *player], 1);
            if !matches!(connection(player).status, Status::Joining) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        run(&mut [server, player], 60);
        connection(player).status.clone()
    }

    /// A player logs in to their account; their car, changed and worn, is kept when they
    /// leave and is theirs again, as it was, when they come back. Wrong passwords and
    /// guests (where there are none) are refused.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_players_car_is_kept_between_sessions() {
        let listener = LoopbackListener::default();
        let (file, mut server) = server_with_accounts(&listener, false);
        with_shop(&mut server, crate::shops::ShopKind::Paint);
        let mut wrong = account_driver(&listener, "Anna", "guess");
        assert!(matches!(
            log_in(&mut server, &mut wrong),
            Status::Refused(_)
        ));
        let mut guest = account_driver(&listener, "Ben", "");
        assert!(matches!(
            log_in(&mut server, &mut guest),
            Status::Refused(_)
        ));

        let mut anna = account_driver(&listener, "anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut anna),
            Status::Joined { .. }
        ));
        assert_eq!(
            connection(&anna).owned.money,
            crate::trade::START_MONEY,
            "a new account's wallet"
        );
        // Repainted in a shop, the engine worn.
        run(&mut [&mut server, &mut anna], 30);
        let build = repaint(&mut anna);
        run(&mut [&mut server, &mut anna], 30);
        teleport(&mut anna, |car| {
            car.drivetrain.engine.damage.head_gasket = 0.25
        });
        run(&mut [&mut server, &mut anna], 30);
        // A tune saved.
        let tune = crate::tunes::Tune {
            name: "Track".into(),
            text: "# car-sim ECU tune\nrev_limit 7100\n".into(),
        };
        let act = protocol::ToServer::Tune(crate::tunes::TuneAct::Save(tune.clone()));
        anna.world_mut().resource_mut::<Connection>().say(&act);
        run(&mut [&mut server, &mut anna], 10);
        assert_eq!(connection(&anna).tunes, std::slice::from_ref(&tune));
        // Twice at once is once too many.
        let mut again = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut again),
            Status::Refused(_)
        ));
        anna.world_mut().resource_mut::<Connection>().close();
        run(&mut [&mut server], 5);

        let mut back = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut back),
            Status::Joined { .. }
        ));
        run(&mut [&mut server, &mut back], 60);
        let car = car(&mut back);
        assert_eq!(car.setup.build.paint, build.paint, "the paint");
        assert_eq!(car.drivetrain.engine.damage.head_gasket, 0.25, "the wear");
        assert_eq!(connection(&back).tunes, [tune], "the tune");
        let _ = std::fs::remove_file(file);
    }

    /// A player at the garage park: a part a shop took off goes into the trunk, is
    /// unloaded into the garage and loaded again, left at a shop; a new car puts the old one
    /// in the garage, and the old one is driven again. All of it is kept when they leave.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_player_keeps_cars_and_parts_in_their_garage() {
        use crate::owned::{Source, Stash};
        use crate::shops::{Shop, ShopKind};
        let listener = LoopbackListener::default();
        let (file, mut server) = server_with_accounts(&listener, false);
        let shops = vec![
            Shop {
                kind: ShopKind::Garage,
                name: "Garages".into(),
                at: Vec2::ZERO,
                sells: Vec::new(),
            },
            Shop {
                kind: ShopKind::Car,
                name: "Parts".into(),
                at: Vec2::new(0.0, 500.0),
                sells: Vec::new(),
            },
        ];
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(shops.clone()));
        let mut anna = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut anna),
            Status::Joined { .. }
        ));
        let catalogue = car(&mut anna).setup.build.catalogue.clone();
        let ids = |items: &[crate::items::Item]| -> Vec<String> {
            (items.iter())
                .map(|item| item.def(&catalogue).id.clone())
                .collect()
        };
        let trunk = |anna: &mut App| ids(&car(anna).setup.cargo);
        let ask = |anna: &mut App, stash: Stash| {
            anna.world_mut()
                .resource_mut::<Connection>()
                .say(&protocol::ToServer::Stash(stash));
        };
        let set_shops = |server: &mut App, shops: Vec<Shop>| {
            let with = server.world_mut().remove_resource::<Server>().unwrap();
            server.insert_resource(with.with_shops(shops));
        };
        // A sport clutch fitted (where the garage was, a tuning shop for a moment): the
        // stock one goes into the trunk. A garage fits nothing.
        let clutch = |anna: &mut App| {
            let car = &car(anna).setup.car;
            let slot =
                crate::fitting::path_of(&catalogue, car, crate::items::Kind::Clutch).unwrap();
            let def = catalogue.defs.iter().position(|d| d.id == "clutch.sport");
            let work = crate::fitting::Work::Fit {
                slots: vec![slot],
                supply: crate::fitting::Supply::Part {
                    def: def.unwrap() as u16,
                    variant: 0,
                    paint: 0,
                },
            };
            anna.world_mut()
                .resource_mut::<Connection>()
                .work(vec![work]);
        };
        clutch(&mut anna);
        run(&mut [&mut server, &mut anna], 30);
        assert!(trunk(&mut anna).is_empty());
        assert!(connection(&anna).refused.is_some());
        let mut tuning = shops.clone();
        tuning[0].kind = ShopKind::Tuning;
        tuning[0].sells = vec!["clutch.*".into()];
        set_shops(&mut server, tuning);
        clutch(&mut anna);
        run(&mut [&mut server, &mut anna], 60);
        assert_eq!(trunk(&mut anna), ["clutch.stock"]);
        assert_eq!(car(&mut anna).setup.build.clutch, 1);
        set_shops(&mut server, shops.clone());
        // Into the garage, and back.
        ask(&mut anna, Stash::Unload { item: 0 });
        run(&mut [&mut server, &mut anna], 30);
        assert!(trunk(&mut anna).is_empty());
        assert_eq!(ids(&connection(&anna).owned.parts), ["clutch.stock"]);
        ask(&mut anna, Stash::Load { item: 0 });
        run(&mut [&mut server, &mut anna], 30);
        assert_eq!(trunk(&mut anna), ["clutch.stock"]);
        assert!(connection(&anna).owned.parts.is_empty());
        // Unloaded again and shipped to the parts shop, which holds it.
        ask(&mut anna, Stash::Unload { item: 0 });
        ask(&mut anna, Stash::Ship { item: 0, shop: 1 });
        run(&mut [&mut server, &mut anna], 30);
        assert_eq!(ids(connection(&anna).owned.held_at(1)), ["clutch.stock"]);
        // Shipping from here to here isn't a thing.
        ask(
            &mut anna,
            Stash::ShipHome {
                from: Source::Here,
                item: 0,
            },
        );
        run(&mut [&mut server, &mut anna], 10);
        assert!(connection(&anna).refused.is_some());
        // A new car (where the garage was, a car dealer for a moment): the sport clutch
        // one goes into the garage.
        let mut dealer = shops.clone();
        dealer[0].kind = ShopKind::Showroom;
        dealer[0].sells = vec!["vireo.*".into()];
        set_shops(&mut server, dealer);
        let buy = |anna: &mut App, trade_in| {
            anna.world_mut()
                .resource_mut::<Connection>()
                .say(&protocol::ToServer::Buy { trim: 1, trade_in });
        };
        buy(&mut anna, false);
        run(&mut [&mut server, &mut anna], 60);
        assert_eq!(connection(&anna).owned.cars.len(), 1);
        // Another, the first traded in: the garage holds as many as before.
        buy(&mut anna, true);
        run(&mut [&mut server, &mut anna], 60);
        assert_eq!(connection(&anna).owned.cars.len(), 1);
        set_shops(&mut server, shops.clone());
        // Driven nearly dry.
        let tank = car(&mut anna).setup.tank.litres;
        teleport(&mut anna, |car| car.refuel(5.0 / tank));
        run(&mut [&mut server, &mut anna], 60);
        assert_eq!(
            car(&mut anna).setup.engine.differentials[0],
            crate::physics::drivetrain::Differential::LIMITED_SLIP,
            "the 1.8"
        );
        // The old one again, as it was (its tank full); the 1.8 goes into the garage.
        ask(&mut anna, Stash::Drive { car: 0 });
        run(&mut [&mut server, &mut anna], 60);
        assert_eq!(car(&mut anna).setup.build.clutch, 1);
        assert!(car(&mut anna).fuel.litres() > 40.0);
        let garage = &connection(&anna).owned.cars;
        assert_eq!(garage.len(), 1);
        // Kept when she leaves.
        anna.world_mut().resource_mut::<Connection>().close();
        run(&mut [&mut server], 5);
        let mut back = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut back),
            Status::Joined { .. }
        ));
        run(&mut [&mut server, &mut back], 30);
        assert_eq!(car(&mut back).setup.build.clutch, 1);
        let owned = &connection(&back).owned;
        assert_eq!(owned.cars.len(), 1);
        assert_eq!(ids(owned.held_at(1)), ["clutch.stock"]);
        let _ = std::fs::remove_file(file);
    }

    /// A player at a used parts shop: what it has, a part bought (paid for, into the
    /// trunk) and sold back (for less, gone); one that's gone or too dear isn't sold. Her
    /// wallet is as it was left when she comes back.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_used_parts_shop_sells_and_buys_parts() {
        use crate::shops::{Shop, ShopKind};
        use crate::trade::{START_MONEY, Trade, buying_price};
        let listener = LoopbackListener::default();
        let (file, mut server) = server_with_accounts(&listener, false);
        let shop = Shop {
            kind: ShopKind::Used,
            name: "Altteile".into(),
            at: Vec2::ZERO,
            sells: vec!["tire.*".into()],
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
        let mut anna = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut anna),
            Status::Joined { .. }
        ));
        let ask = |anna: &mut App, trade: Trade| {
            anna.world_mut()
                .resource_mut::<Connection>()
                .say(&protocol::ToServer::Trade(trade));
        };
        ask(&mut anna, Trade::Look);
        run(&mut [&mut server, &mut anna], 30);
        let stock = connection(&anna).stock.clone().expect("what the shop has");
        assert!(!stock.parts.is_empty());
        let ware = stock.parts[0].clone();
        assert!(ware.price > 0 && ware.price < START_MONEY);
        // Bought: paid for, in the trunk, gone from the shop.
        ask(&mut anna, Trade::BuyPart { ware: ware.id });
        run(&mut [&mut server, &mut anna], 30);
        assert_eq!(connection(&anna).owned.money, START_MONEY - ware.price);
        assert_eq!(car(&mut anna).setup.cargo, std::slice::from_ref(&ware.item));
        let stock = connection(&anna).stock.clone().unwrap();
        assert!(stock.parts.iter().all(|w| w.id != ware.id));
        // Not twice.
        ask(&mut anna, Trade::BuyPart { ware: ware.id });
        run(&mut [&mut server, &mut anna], 30);
        assert!(connection(&anna).refused.is_some());
        assert_eq!(connection(&anna).owned.money, START_MONEY - ware.price);
        // Sold back, for less.
        let catalogue = car(&mut anna).setup.build.catalogue.clone();
        let paid = buying_price(&catalogue, &ware.item);
        assert!(paid < ware.price);
        ask(
            &mut anna,
            Trade::Sell {
                from: crate::owned::Source::Trunk,
                item: 0,
            },
        );
        run(&mut [&mut server, &mut anna], 30);
        assert!(car(&mut anna).setup.cargo.is_empty());
        let money = START_MONEY - ware.price + paid;
        assert_eq!(connection(&anna).owned.money, money);
        // Kept as it is.
        anna.world_mut().resource_mut::<Connection>().close();
        run(&mut [&mut server], 5);
        let mut back = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut back),
            Status::Joined { .. }
        ));
        assert_eq!(connection(&back).owned.money, money);
        assert!(car(&mut back).setup.cargo.is_empty());
        let _ = std::fs::remove_file(file);
    }

    /// A player at a used car dealer: a worn car bought with the new one traded in (worth
    /// something there; driven, worn as it was sold; nothing parked), then another without
    /// (the old one into the garage), if there's money enough, else not.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_used_car_dealer_sells_worn_cars() {
        use crate::shops::{Shop, ShopKind};
        use crate::trade::{START_MONEY, Trade, trade_in_price};
        let listener = LoopbackListener::default();
        let (file, mut server) = server_with_accounts(&listener, false);
        let shop = Shop {
            kind: ShopKind::UsedCars,
            name: "Gebrauchte".into(),
            at: Vec2::ZERO,
            sells: vec!["vireo.*".into()],
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
        let mut anna = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut anna),
            Status::Joined { .. }
        ));
        let ask = |anna: &mut App, trade: Trade| {
            anna.world_mut()
                .resource_mut::<Connection>()
                .say(&protocol::ToServer::Trade(trade));
        };
        ask(&mut anna, Trade::Look);
        run(&mut [&mut server, &mut anna], 30);
        let mut cars = connection(&anna).stock.clone().expect("the cars").cars;
        assert_eq!(cars.len(), crate::trade::USED_CARS);
        cars.sort_by_key(|w| w.price);
        let (first, second) = (cars[0].clone(), cars[1].clone());
        assert!(first.price <= START_MONEY);
        // The new car traded in.
        let catalogue = car(&mut anna).setup.build.catalogue.clone();
        let credit = trade_in_price(&catalogue, &car(&mut anna).setup.car, &[]);
        assert!(credit > 0);
        ask(
            &mut anna,
            Trade::BuyCar {
                ware: first.id,
                trade_in: true,
            },
        );
        run(&mut [&mut server, &mut anna], 60);
        let money = START_MONEY - first.price + credit;
        assert_eq!(connection(&anna).owned.money, money);
        assert!(connection(&anna).owned.cars.is_empty(), "traded in");
        assert_eq!(car(&mut anna).setup.car.paint, first.car.paint);
        let worn = car(&mut anna).corners[0].tread.wear[2];
        assert!(worn > 0.05, "worn tires: {worn}");
        // Another, the first parked (if there's money enough).
        ask(
            &mut anna,
            Trade::BuyCar {
                ware: second.id,
                trade_in: false,
            },
        );
        run(&mut [&mut server, &mut anna], 60);
        if money >= second.price {
            assert_eq!(connection(&anna).owned.money, money - second.price);
            assert_eq!(connection(&anna).owned.cars.len(), 1, "the old one parked");
            assert_eq!(car(&mut anna).setup.car.paint, second.car.paint);
        } else {
            assert!(connection(&anna).refused.is_some());
            assert_eq!(connection(&anna).owned.money, money);
            assert!(connection(&anna).owned.cars.is_empty());
        }
        // Gone from the dealer's (what was bought).
        let cars = connection(&anna).stock.clone().unwrap().cars;
        assert!(cars.iter().all(|w| w.id != first.id));
        let _ = std::fs::remove_file(file);
    }

    /// The impound lot gives a player's impounded cars back, each for its fine: the wallet
    /// debited, the car into the garage; refused without the money.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_impound_lot_gives_a_car_back_for_its_fine() {
        use super::server::Peer;
        use crate::owned::Parked;
        use crate::saved::Condition;
        use crate::shops::{Shop, ShopKind};
        use crate::trade::{LEAST_FINE, START_MONEY, Trade};
        let listener = LoopbackListener::default();
        let (file, mut server) = server_with_accounts(&listener, false);
        let shop = Shop {
            kind: ShopKind::Impound,
            name: "Verwahrplatz".into(),
            at: Vec2::ZERO,
            sells: Vec::new(),
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
        let mut anna = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut anna),
            Status::Joined { .. }
        ));
        // Two cars of hers impounded (as a bust leaves them: copies of the one she drives).
        let mut peers = server.world_mut().query::<&mut Peer>();
        for mut peer in peers.iter_mut(server.world_mut()) {
            let (spec, car) = peer.shadow.kept().expect("her car");
            let parked = Parked {
                spec: spec.clone(),
                condition: Condition::of(car),
            };
            peer.owned.impounded = vec![parked.clone(), parked];
            peer.owned.touch();
        }
        let ask = |anna: &mut App, trade: Trade| {
            anna.world_mut()
                .resource_mut::<Connection>()
                .say(&protocol::ToServer::Trade(trade));
        };
        ask(&mut anna, Trade::Look);
        run(&mut [&mut server, &mut anna], 30);
        let impounded = connection(&anna).stock.clone().expect("the lot").impounded;
        assert_eq!(impounded.len(), 2);
        let fine = impounded[0].fine;
        assert!((LEAST_FINE..=START_MONEY).contains(&fine), "{fine}");
        assert!(connection(&anna).owned.cars.is_empty());
        ask(&mut anna, Trade::Release { car: 0 });
        run(&mut [&mut server, &mut anna], 30);
        let owned = connection(&anna).owned.clone();
        assert_eq!(owned.money, START_MONEY - fine);
        assert_eq!(owned.cars.len(), 1, "into the garage");
        assert_eq!(owned.impounded, 1);
        assert_eq!(connection(&anna).stock.clone().unwrap().impounded.len(), 1);
        // Broke: the other stays.
        for mut peer in peers.iter_mut(server.world_mut()) {
            peer.money = 0;
        }
        ask(&mut anna, Trade::Release { car: 0 });
        run(&mut [&mut server, &mut anna], 30);
        assert!(connection(&anna).refused.is_some());
        assert_eq!(connection(&anna).owned.impounded, 1);
        assert_eq!(connection(&anna).owned.cars.len(), 1);
        let _ = std::fs::remove_file(file);
    }

    /// Runs a while with the database answering on its thread.
    #[cfg(not(target_arch = "wasm32"))]
    fn settle(apps: &mut [&mut App]) {
        for _ in 0..40 {
            run(apps, 1);
            std::thread::sleep(Duration::from_millis(2));
        }
        run(apps, 20);
    }

    /// Two players at the marketplace: Anna offers a part from her garage (locked there,
    /// gone from what she owns), Ben sees it and buys it (not at another price, and only
    /// once): the money goes to her, the part to his garage. She takes another offer back
    /// (into her garage; it can't be bought then), and is paid for a third while she's
    /// away. A guest can buy but not offer.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn players_trade_at_the_marketplace() {
        use super::server::Peer;
        use crate::shops::{Shop, ShopKind};
        use crate::trade::{Offering, Origin, START_MONEY, Trade};
        let listener = LoopbackListener::default();
        let (file, mut server) = server_with_accounts(&listener, true);
        let shop = Shop {
            kind: ShopKind::Market,
            name: "Markt".into(),
            at: Vec2::ZERO,
            sells: Vec::new(),
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
        let mut anna = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut anna),
            Status::Joined { .. }
        ));
        let mut ben = account_driver(&listener, "Ben", "secret");
        assert!(matches!(
            log_in(&mut server, &mut ben),
            Status::Joined { .. }
        ));
        let catalogue = car(&mut anna).setup.build.catalogue.clone();
        // Three parts in Anna's garage, there for the test.
        let clutch = |id: &str| {
            let def = catalogue.defs.iter().position(|d| d.id == id).unwrap();
            crate::items::Item::new(&catalogue, def, 0)
        };
        let parts = [
            clutch("clutch.sport"),
            clutch("clutch.race"),
            clutch("clutch.stock"),
        ];
        let mut peers = server.world_mut().query::<&mut Peer>();
        for mut peer in peers.iter_mut(server.world_mut()) {
            if peer.name.as_deref() == Some("Anna") {
                peer.owned.parts = parts.to_vec();
                peer.owned.touch();
            }
        }
        let ask = |player: &mut App, trade: Trade| {
            player
                .world_mut()
                .resource_mut::<Connection>()
                .say(&protocol::ToServer::Trade(trade));
        };
        let offer = |anna: &mut App, price| {
            let what = Offering::Part {
                from: Origin::Garage,
                item: 0,
            };
            ask(anna, Trade::Offer { what, price });
        };
        offer(&mut anna, 12_000);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        assert_eq!(connection(&anna).owned.parts, parts[1..], "locked there");
        let market = connection(&anna).market.clone().expect("the offers");
        assert_eq!(market.offers.len(), 1);
        assert!(market.offers[0].mine);
        // Ben looks and buys.
        ask(&mut ben, Trade::Look);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        let offers = connection(&ben).market.clone().expect("the offers").offers;
        assert_eq!(offers.len(), 1);
        let first = offers[0].clone();
        assert!(!first.mine);
        assert_eq!(first.seller, "Anna");
        assert_eq!(first.what, crate::trade::Offered::Part(parts[0].clone()));
        let buy = |ben: &mut App, offer: u64, price| ask(ben, Trade::BuyOffer { offer, price });
        buy(&mut ben, first.id, 9_000);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        assert!(connection(&ben).refused.is_some(), "another price");
        assert!(connection(&ben).owned.parts.is_empty());
        buy(&mut ben, first.id, 12_000);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        assert_eq!(connection(&ben).owned.parts, [parts[0].clone()]);
        assert_eq!(connection(&ben).owned.money, START_MONEY - 12_000);
        assert_eq!(connection(&anna).owned.money, START_MONEY + 12_000);
        assert!(connection(&ben).market.as_ref().unwrap().offers.is_empty());
        buy(&mut ben, first.id, 12_000);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        assert!(connection(&ben).refused.is_some(), "sold already");
        assert_eq!(connection(&ben).owned.money, START_MONEY - 12_000);
        // Offered and taken back.
        offer(&mut anna, 5_000);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        assert_eq!(connection(&anna).owned.parts, parts[2..]);
        let second = connection(&anna).market.clone().unwrap().offers[0].clone();
        ask(&mut anna, Trade::Withdraw { offer: second.id });
        settle(&mut [&mut server, &mut anna, &mut ben]);
        assert_eq!(connection(&anna).owned.parts.len(), 2);
        assert!(connection(&anna).owned.parts.contains(&parts[1]));
        buy(&mut ben, second.id, 5_000);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        assert!(connection(&ben).refused.is_some(), "taken back");
        // Offered, and bought while she's away: paid all the same.
        offer(&mut anna, 2_500);
        settle(&mut [&mut server, &mut anna, &mut ben]);
        let third = connection(&anna).market.clone().unwrap().offers[0].clone();
        anna.world_mut().resource_mut::<Connection>().close();
        run(&mut [&mut server, &mut ben], 5);
        buy(&mut ben, third.id, 2_500);
        settle(&mut [&mut server, &mut ben]);
        assert_eq!(connection(&ben).owned.parts.len(), 2);
        let mut back = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut back),
            Status::Joined { .. }
        ));
        assert_eq!(connection(&back).owned.money, START_MONEY + 12_000 + 2_500);
        assert_eq!(connection(&back).owned.parts.len(), 1);
        // A guest buys, but can't offer.
        let mut cleo = account_driver(&listener, "Cleo", "");
        assert!(matches!(
            log_in(&mut server, &mut cleo),
            Status::Joined { .. }
        ));
        offer(&mut back, 3_000);
        settle(&mut [&mut server, &mut back, &mut cleo]);
        let fourth = connection(&back).market.clone().unwrap().offers[0].clone();
        buy(&mut cleo, fourth.id, 3_000);
        settle(&mut [&mut server, &mut back, &mut cleo]);
        assert_eq!(connection(&cleo).owned.parts.len(), 1);
        assert_eq!(connection(&cleo).owned.money, START_MONEY - 3_000);
        assert_eq!(connection(&back).owned.money, START_MONEY + 17_500);
        let what = Offering::Part {
            from: Origin::Garage,
            item: 0,
        };
        ask(&mut cleo, Trade::Offer { what, price: 100 });
        settle(&mut [&mut server, &mut cleo]);
        assert!(connection(&cleo).refused.is_some());
        assert_eq!(connection(&cleo).owned.parts.len(), 1);
        let _ = std::fs::remove_file(file);
    }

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

    #[test]
    fn a_joining_player_is_told_the_shops_and_events() {
        let listener = LoopbackListener::default();
        let spawn = Spawn::parse("100 -200 90").unwrap();
        let shops = crate::shops::parse("gas 10 20 Pumps\ndyno -5 7 Rollers").unwrap();
        let events = crate::events::parse("hunt 30 40 Hunt").unwrap();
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
        assert_eq!(connection(&anna).events, events);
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
        teleport(&mut ben, |car| car.body.position.x = width - 0.5);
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
        teleport(&mut ben, |car| car.body.position.x = width - 0.5);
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
        teleport(&mut ben, |car| car.body.position.x = 30.0);
        run(&mut [&mut server, &mut anna, &mut ben], 30);
        assert_eq!(ghosts(&mut anna), 0, "clear of Ben, no ghost");
        assert_eq!(ghosts(&mut ben), 0);
    }

    /// On a server, the traffic is the server's: a player sees its cars near them where
    /// the server has them, sent like any car (looks, no name), and none of their own.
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
        let on_server: Vec<(u32, Vec3, Looks)> = (server.world_mut())
            .query::<(&TrafficCar, &Transform, &Looks)>()
            .iter(server.world())
            .map(|(car, at, looks)| (car.id, at.translation, looks.clone()))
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
            assert_eq!(looks.as_ref(), Some(factory));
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
    fn move_to_realm(server: &mut App, name: &str, realm: crate::traffic::Realm) {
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

    /// The round a player is in, as they were told.
    fn round(app: &App) -> Option<crate::events::round::Round> {
        connection(app).round.clone()
    }

    fn act(app: &mut App, action: crate::events::round::Action) {
        app.world_mut().resource_mut::<Connection>().act(action);
    }

    /// A car hunt: into the lobby on the marker, the hunted's part handed over, the
    /// settings, the start; the round in a realm of its own; the hunted caught standing
    /// still; everyone back in the lobby, told how it ended.
    #[test]
    fn a_car_hunt_runs_in_a_realm_of_its_own() {
        use crate::events::hunt::{Ending, Settings};
        use crate::events::round::{Action, Game, Outcome, Phase};
        let listener = LoopbackListener::default();
        let events = crate::events::parse("hunt 0 0 Hunt").unwrap();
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
        // Only the hunted sets things and starts.
        act(all[2], Action::Start);
        run(&mut all, 5);
        act(all[1], Action::Host(ben_id));
        let settings = Settings {
            head_start: 2,
            traffic: false,
            ..Settings::default()
        };
        run(&mut all, 5);
        act(all[1], Action::Game(Game::Hunt(settings)));
        run(&mut all, 5);
        let lobby = round(all[1]).unwrap();
        assert_eq!(lobby.host, ben_id);
        assert!(!lobby.running());
        assert_eq!(
            lobby.game,
            Game::Hunt(Settings::default()),
            "Anna isn't hunted any more"
        );
        act(all[2], Action::Game(Game::Hunt(settings)));
        act(all[2], Action::Start);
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
        let events = crate::events::parse("hunt 0 0 Hunt").unwrap();
        let mut server = server(listener);
        (server.world_mut().resource_mut::<Server>()).set_events(events);
        server
    }

    /// Enter held (never released, as test apps don't clear their input): a player stopped
    /// on an event's marker chooses to go in.
    fn choosing() -> ButtonInput<KeyCode> {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Enter);
        keys
    }

    /// A player's game with the events' lobby, the car hunt at the origin on its map.
    fn hunter(listener: &LoopbackListener, name: &str, x: f32) -> App {
        use crate::car::Held;
        use crate::events::{Events, Placed, lobby::LobbyPlugin};
        let event = crate::events::parse("hunt 0 0 Hunt").unwrap().remove(0);
        let mut app = player(listener, name, x);
        app.add_plugins(LobbyPlugin)
            .init_resource::<Held>()
            .insert_resource(choosing())
            .insert_resource(Events {
                list: vec![Placed {
                    event,
                    marker: Vec2::ZERO,
                }],
            });
        app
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
        teleport(all[k], |car| car.body.position.x += 30.0);
        run(&mut all, 30);
        assert!(round(all[k]).unwrap().running(), "nobody touched yet");
        let at = car(all[h]).body.position;
        teleport(all[k], |car| car.body.position = at + Vec3::X * 1.5);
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

    /// A player's game in a car hunt: stopping on the marker goes in, the round lends
    /// the cars it says, holds the hunters for the head start and sets what R does; at
    /// the end everyone has their own car back, as it was.
    #[test]
    fn a_hunt_lends_cars_and_gives_them_back() {
        use crate::car::{Held, ResetRule};
        use crate::events::hunt::{Cars, Settings};
        use crate::events::round::{Action, Game};
        let listener = LoopbackListener::default();
        let mut server = hunt_server(&listener);
        let mut anna = hunter(&listener, "Anna", 0.0);
        let mut ben = hunter(&listener, "Ben", 3.0);
        teleport(&mut anna, |car| car.refuel(0.5));
        let mut all = [&mut server, &mut anna, &mut ben];
        run(&mut all, 30);
        let annas_fuel = car(all[1]).fuel.litres();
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
            cars: Cars::Factory,
            traffic: false,
            ..Settings::default()
        };
        act(all[h], Action::Game(Game::Hunt(settings)));
        act(all[h], Action::Start);
        run(&mut all, 10);
        // Lent cars come full.
        let full = car(all[1]).setup.tank.litres;
        let fuel = |app: &mut App| car(app).fuel.litres();
        assert!((fuel(all[1]) - full).abs() < 0.01, "Anna's lent car");
        // The server lends the same.
        let on_server = |server: &mut App| {
            let mut peers = server.world_mut().query::<&super::server::Peer>();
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
        assert_eq!(rule(all[0], all[h]), ResetRule::Road);
    }

    /// A race event at the origin, with a square loop 400 m a side around it: its
    /// checkpoints in the middle of each side (the first on the north side, going east),
    /// two grid spots just before the first.
    fn race_event() -> crate::events::Event {
        use crate::events::race::{GridSpot, Route};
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
            name: "Races".into(),
            at: Vec2::ZERO,
            routes: vec![Route {
                name: "Square".into(),
                looped: true,
                grid: vec![spot(-10.0, -198.5), spot(-16.0, -201.5)],
                checkpoints: vec![line[0], line[2], line[4], line[6]],
                widths: vec![6.0; line.len()],
                marks: vec![0, 2, 4, 6, 8],
                line,
            }],
            escapes: Vec::new(),
            start: None,
            strip: None,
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
                    event: race_event(),
                    marker: Vec2::ZERO,
                }],
            });
        app
    }

    /// Drives a player's car (by hand) along the course from `from` to `to` metres, a few
    /// frames every 8 m, everyone's games running.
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
            teleport(all[who], |car| {
                car.body.position = Vec3::new(p.x, car.body.position.y, p.y);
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
        let listener = LoopbackListener::default();
        let mut server = race_server(&listener);
        let mut anna = racer(&listener, "Anna", 0.0);
        let mut ben = racer(&listener, "Ben", 3.0);
        let mut all = [&mut server, &mut anna, &mut ben];
        run(&mut all, 20);
        // Stopped on the marker, asked what to do: race.
        assert!(
            all[1]
                .world()
                .resource::<crate::events::lobby::EventState>()
                .choosing
                .is_some()
        );
        act(all[1], Action::Enter(0));
        run(&mut all, 5);
        act(all[2], Action::Enter(0));
        run(&mut all, 5);
        let lobby = round(all[2]).expect("Ben is in the lobby");
        assert_eq!(lobby.players.len(), 2);
        assert!(matches!(lobby.game, Game::Race(_)));
        let settings = Settings {
            laps: 1,
            collisions: false,
            ..Settings::default()
        };
        act(all[2], Action::Start);
        act(all[1], Action::Game(Game::Race(settings.clone())));
        act(all[1], Action::Start);
        run(&mut all, 10);
        let running = round(all[2]).unwrap();
        assert!(running.running(), "Anna, the host, started it");
        assert_eq!(running.game, Game::Race(settings));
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
            assert!(matches!(rule(all[0], all[i]), ResetRule::Spot(..)));
        }
        run(&mut all, (COUNTDOWN / FRAME) as usize + 10);
        assert!(!all[1].world().resource::<Held>().0, "go");
        // Anna drives through the first gates, then cuts across past the next one: it
        // doesn't count until she goes back through it.
        let gates = &course.gates;
        drive_along(&mut all, 1, &course, 20.0, gates[1].s + 5.0);
        let passed = |app: &App| round(app).unwrap().standing().unwrap().racers[0].gates;
        assert_eq!(passed(all[2]), 2);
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
    }

    /// The trim with `id` in the built-in catalogue, by its place.
    fn trim(id: &str) -> u16 {
        (crate::catalogue::builtin().trims.iter())
            .position(|trim| trim.id == id)
            .unwrap() as u16
    }

    /// The AI drivers on the server: their players' numbers.
    fn bots(server: &mut App) -> Vec<protocol::PlayerId> {
        (server.world_mut().query::<&server::Peer>())
            .iter(server.world())
            .filter(|peer| peer.bot.is_some())
            .map(|peer| peer.id)
            .collect()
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
    const CLIMB: &str = "race -62 2280 Races\nroute sprint Short climb\n  \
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
                    event: events[0].clone(),
                    marker,
                }],
            });
        let mut all = [&mut server, &mut anna];
        run(&mut all, 20);
        // The route's racing line was built as the events came on the map.
        let lines = all[0].world().resource::<crate::events::rounds::Lines>();
        assert!(lines.get(0, 0).is_some(), "the racing line built");
        act(all[1], Action::Enter(0));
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
        // Off the grid, Anna's game drives the AI drivers' cars on itself (`remote`): the
        // server sends them whole like any car that shows a name.
        all[1].insert_resource(remote::DrivenHere(remote::NEAREST));
        let mut frames = (COUNTDOWN / FRAME) as usize + 120;
        run(&mut all, frames);
        let cost = all[1].world().resource::<remote::Cost>();
        let (steps, time, loaded, agreed) = cost.all;
        println!(
            "Two AI drivers' cars driven on here: {steps} steps at {:.0} µs, {loaded} whole \
             states loaded, {agreed} agreed with",
            time.as_secs_f64() * 1e6 / steps.max(1) as f64
        );
        assert!(steps > 2 * 120 * 2, "{steps} steps");
        assert!(loaded > 0 && agreed > 0, "{loaded} loaded, {agreed} agreed");
        all[1].insert_resource(remote::DrivenHere(0));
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
        let mut terrain = Terrain::baked();
        terrain.obstacles = crate::obstacles::build(&terrain);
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
                                event: event.clone(),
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
                    act(player, Action::Enter((i / humans) as u16));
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
            teleport(player, |car| {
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
                            event: event.clone(),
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
        act(all[1], Action::Enter(0));
        act(all[3], Action::Enter(1));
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
        act(all[2], Action::Enter(0));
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
        act(all[1], Action::Enter(0));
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
                        event: square.clone(),
                        marker: Vec2::ZERO,
                    }],
                });
            app
        };
        let mut anna = racer("Anna", 0.0);
        let mut ben = racer("Ben", 3.0);
        teleport(&mut anna, |car| car.refuel(0.5));
        teleport(&mut ben, |car| car.refuel(0.3));
        let mut all = [&mut server, &mut anna, &mut ben];
        run(&mut all, 20);
        act(all[1], Action::Enter(0));
        run(&mut all, 5);
        act(all[2], Action::Enter(0));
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
        act(all[2], Action::Enter(0));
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
        assert!((after.best[0].time - time).abs() < 0.01);
        // Ben's lobby, on the same route, sees it too.
        assert_eq!(round(all[2]).unwrap().best, after.best);
    }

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
            let mut peers = server.world_mut().query::<&super::server::Peer>();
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
        let notice = all[1].world().resource::<Spectating>().0.clone();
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
    fn peer_mut<'a>(server: &'a mut App, name: &str) -> Mut<'a, super::server::Peer> {
        let mut peers = server.world_mut().query::<&mut super::server::Peer>();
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
            let mut peers = all[0].world_mut().query::<(&super::server::Peer, &Realm)>();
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

    /// A link that hands over what came in with the datagrams first (states and traffic
    /// overtaking the stream, as they may on the internet).
    struct Overtaking {
        link: link::Loopback,
        held: std::collections::VecDeque<Vec<u8>>,
    }

    impl link::Link for Overtaking {
        fn send(&mut self, reliable: bool, message: Vec<u8>) {
            self.link.send(reliable, message);
        }
        fn receive(&mut self) -> Option<Vec<u8>> {
            while let Some(message) = self.link.receive() {
                self.held.push_back(message);
            }
            let datagram = self.held.iter().position(|m| {
                let catalogue = crate::catalogue::builtin();
                let message = wire::decode_with::<protocol::ToClient>(m, Some(&catalogue));
                message.is_some_and(|m| !m.reliable())
            });
            match datagram {
                Some(i) => self.held.remove(i),
                None => self.held.pop_front(),
            }
        }
        fn is_open(&self) -> bool {
            self.link.is_open()
        }
        fn close(&mut self) {
            self.link.close();
        }
    }

    /// A car's first state arriving before its looks: the car still gets them, and its
    /// name.
    #[test]
    fn a_state_overtaking_the_looks_still_shows_the_car() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = player(&listener, "Anna", 0.0);
        let link = Overtaking {
            link: listener.connect(),
            held: Default::default(),
        };
        let mut ben = app();
        let terrain = Terrain::flat();
        let car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 30.0, 0.0, 0.0);
        ben.add_systems(Update, (crate::looks::show_cars, put_car))
            .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
            .init_resource::<crate::input::WheelInput>()
            .insert_resource(PutCar(Some(crate::snapshot::save(&car))))
            .insert_resource(Connection::new(link, "Ben", &terrain));
        ben.world_mut().spawn((
            Transform::default(),
            Looks::of(&car.setup),
            Motion::of(&car),
            car,
        ));
        run(&mut [&mut server, &mut anna, &mut ben], 60);
        let seen = remote(&mut ben);
        assert_eq!(seen.len(), 1);
        assert!(seen[0].2.is_some(), "Anna's car has its looks");
        assert_eq!(seen[0].3.as_deref(), Some("Anna"));
    }

    /// A way to the server over bad wifi: `delay` frames each way, every `every` frames
    /// a stall of `stall` frames in which nothing gets through (reliable messages come
    /// after it, datagrams sent in it are lost), and one datagram in `drop` lost anyway.
    struct Flaky {
        link: link::Loopback,
        delay: usize,
        every: usize,
        stall: usize,
        drop: usize,
        frame: usize,
        count: usize,
        incoming: std::collections::VecDeque<(usize, Vec<u8>)>,
        outgoing: std::collections::VecDeque<(usize, bool, Vec<u8>)>,
    }

    impl Flaky {
        fn new(link: link::Loopback) -> Self {
            Self {
                link,
                delay: 3,
                every: 240,
                stall: 90,
                drop: 5,
                frame: 0,
                count: 0,
                incoming: default(),
                outgoing: default(),
            }
        }

        fn stalled(&self, frame: usize) -> bool {
            frame % self.every >= self.every - self.stall
        }

        /// Whether a message sent now is lost.
        fn lost(&mut self, reliable: bool) -> bool {
            self.count += 1;
            !reliable && (self.stalled(self.frame) || self.count.is_multiple_of(self.drop))
        }
    }

    impl link::Link for Flaky {
        fn send(&mut self, reliable: bool, message: Vec<u8>) {
            if !self.lost(reliable) {
                self.outgoing.push_back((self.frame, reliable, message));
            }
        }

        fn receive(&mut self) -> Option<Vec<u8>> {
            let (frame, delay, open) = (self.frame, self.delay, !self.stalled(self.frame));
            let due = move |sent: usize| open && sent + delay <= frame;
            while self.outgoing.front().is_some_and(|(sent, ..)| due(*sent)) {
                let (_, reliable, message) = self.outgoing.pop_front().unwrap();
                self.link.send(reliable, message);
            }
            while let Some(message) = self.link.receive() {
                let reliable = super::wire::decode::<super::protocol::ToClient>(&message)
                    .is_none_or(|message| message.reliable());
                if !self.lost(reliable) {
                    self.incoming.push_back((frame, message));
                }
            }
            if self.incoming.front().is_some_and(|(came, _)| due(*came)) {
                return self.incoming.pop_front().map(|(_, message)| message);
            }
            self.frame += 1;
            None
        }

        fn is_open(&self) -> bool {
            self.link.is_open()
        }

        fn close(&mut self) {
            self.link.close();
        }
    }

    /// Over bad wifi (stalls of 1.5 s every 4 s, a datagram in 5 lost, 50 ms each way),
    /// coasting on the fuel cut now and then, the server's states of Anna's car are taken
    /// up (a state on the fuel cut didn't load once, and the game ignored the server's word
    /// from then on; found by the user, playing over wifi).
    #[test]
    fn over_bad_wifi_the_server_keeps_correcting_our_car() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = driver_over(Flaky::new(listener.connect()), "Anna", Vec2::ZERO);
        run(&mut [&mut server, &mut anna], 120);
        let (mut corrected, mut coasted) = (0, false);
        for frame in 0..2400 {
            let t = frame as f32 * FRAME as f32;
            let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
            wheel.throttle = Some((0.2 + 0.8 * (t * 0.8).sin()).max(0.0));
            wheel.steer = Some(0.4 * (t * 0.5).sin());
            run(&mut [&mut server, &mut anna], 1);
            coasted |= car(&mut anna)
                .drivetrain
                .engine
                .exhaust_lambda
                .is_infinite();
            let prediction = anna.world().resource::<super::predict::Prediction>();
            corrected = corrected.max(prediction.corrections().0);
        }
        assert!(coasted, "never on the fuel cut");
        assert!(corrected > 5, "corrected {corrected} times");
    }

    /// A way to the server over wifi saving power: what's sent waits for the next of the
    /// radio's wake-ups, which come 1 to 20 frames apart (17 to 330 ms), each way; nothing
    /// is lost.
    struct Bursty {
        link: link::Loopback,
        frame: usize,
        /// The frames the radio wakes up in, each way, and the next of each.
        wakes: [usize; 2],
        turn: [usize; 2],
        incoming: std::collections::VecDeque<Vec<u8>>,
        outgoing: std::collections::VecDeque<(bool, Vec<u8>)>,
    }

    /// Frames between the radio's wake-ups, in turn.
    const WAKES: [usize; 12] = [3, 18, 6, 12, 1, 20, 9, 15, 4, 7, 19, 2];

    impl Bursty {
        fn new(link: link::Loopback) -> Self {
            Self {
                link,
                frame: 0,
                wakes: [WAKES[0], WAKES[5]],
                turn: [0, 5],
                incoming: default(),
                outgoing: default(),
            }
        }

        /// Whether the radio's awake this frame for way `i` (0 out, 1 in).
        fn awake(&mut self, i: usize) -> bool {
            if self.frame < self.wakes[i] {
                return false;
            }
            self.turn[i] = (self.turn[i] + 1) % WAKES.len();
            self.wakes[i] = self.frame + WAKES[self.turn[i]];
            true
        }
    }

    impl link::Link for Bursty {
        fn send(&mut self, reliable: bool, message: Vec<u8>) {
            self.outgoing.push_back((reliable, message));
        }

        fn receive(&mut self) -> Option<Vec<u8>> {
            if let Some(message) = self.incoming.pop_front() {
                return Some(message);
            }
            if self.awake(0) {
                for (reliable, message) in std::mem::take(&mut self.outgoing) {
                    self.link.send(reliable, message);
                }
            }
            if self.awake(1) {
                while let Some(message) = self.link.receive() {
                    self.incoming.push_back(message);
                }
            }
            self.frame += 1;
            self.incoming.pop_front()
        }

        fn is_open(&self) -> bool {
            self.link.is_open()
        }

        fn close(&mut self) {
            self.link.close();
        }
    }

    /// Over wifi that delivers in bursts up to a third of a second apart (as the user's
    /// friend's did: 70 % of their steps driven without their input, the offset moved
    /// every second), the server soon waits long enough for the inputs, and keeps doing
    /// so.
    #[test]
    fn over_bursty_wifi_the_server_waits_for_the_inputs() {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let mut anna = driver_over(Bursty::new(listener.connect()), "Anna", Vec2::ZERO);
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(0.4);
        run(&mut [&mut server, &mut anna], 600);
        let timing = |server: &mut App| {
            let mut peers = server.world_mut().query::<&super::server::Peer>();
            peers.single(server.world()).unwrap().shadow.timing()
        };
        let (mut steps, mut guessed, mut moved) = (0, 0, 0);
        let mut last = timing(&mut server);
        for _ in 0..1800 {
            run(&mut [&mut server, &mut anna], 1);
            let now = timing(&mut server);
            if now.0 < last.0 {
                // (Logged and begun afresh.)
                last = (0, 0, 0);
            }
            steps += now.0 - last.0;
            guessed += now.1 - last.1;
            moved += now.2 - last.2;
            last = now;
        }
        println!("{guessed} of {steps} steps guessed, the offset moved {moved} times");
        assert!(steps > 3000, "{steps} steps");
        assert!(guessed * 100 < steps, "{guessed} of {steps} steps guessed");
        assert!(moved <= 3, "the offset moved {moved} times");
    }

    /// How far what a watcher's game draws of another car is from the server's car at the
    /// time it's drawn as of: the body's height (m), pitch and roll (degrees), the height
    /// of the lowest point of each tire (m), each the least and the most of drawn minus
    /// true; and the least and most the tires are drawn over the ground (pressed into it:
    /// negative), and the true car's are.
    #[derive(Clone, Copy, Debug, Default)]
    struct Bounce {
        height: (f32, f32),
        pitch: (f32, f32),
        roll: (f32, f32),
        tires: (f32, f32),
        over: (f32, f32),
        truly_over: (f32, f32),
        /// How far along the ground from the true car it was drawn at the most (m).
        place: f32,
        /// With the car driven on here (`remote`): the steps that took and how long each
        /// (µs), and how many whole states were loaded and agreed with.
        driven: Option<(usize, f64, usize, usize)>,
        frames: usize,
        /// How long past the car's latest state it was drawn, on average (s).
        ahead: f64,
    }

    impl Bounce {
        fn print(&self, name: &str) {
            let b = self;
            println!(
                "{name} ({} frames, {:.0} ms past the latest state): height {:+.3}..{:+.3} m, pitch {:+.2}..{:+.2}°, roll \
                 {:+.2}..{:+.2}°, tires {:+.3}..{:+.3} m, over the ground {:+.3}..{:+.3} m \
                 (truly {:+.3}..{:+.3})",
                b.frames,
                b.ahead * 1000.0,
                b.height.0,
                b.height.1,
                b.pitch.0,
                b.pitch.1,
                b.roll.0,
                b.roll.1,
                b.tires.0,
                b.tires.1,
                b.over.0,
                b.over.1,
                b.truly_over.0,
                b.truly_over.1
            );
            println!("    up to {:.3} m from its place", b.place);
            if let Some((steps, each, loaded, agreed)) = b.driven {
                println!(
                    "    driven on here: {steps} steps ({:.0} a second) at {each:.0} µs, \
                     {loaded} whole states loaded, {agreed} agreed with",
                    steps as f64 / (b.frames as f64 * FRAME).max(1.0)
                );
            }
        }
    }

    /// A car's pose as drawn or as the server has it: when, the chassis frame, the wheels.
    type Posed = (f64, Vec3, Quat, Motion);

    fn pitch_roll(rotation: Quat) -> (f32, f32) {
        let pitch = (rotation * Vec3::NEG_Z).y.asin().to_degrees();
        let roll = (rotation * Vec3::X).y.asin().to_degrees();
        (pitch, roll)
    }

    /// The lowest points of the four tires.
    fn tires(looks: &Looks, (_, position, rotation, motion): &Posed) -> [Vec3; 4] {
        std::array::from_fn(|corner| {
            let pose = looks.corner_pose(corner, &motion.wheels);
            let contact = pose.contact_point(looks.axles[corner / 2].radius);
            *position + *rotation * contact
        })
    }

    /// Where Ben drives while Anna watches.
    #[derive(Clone, Copy, PartialEq)]
    enum Drive {
        /// On flat ground: a launch at full throttle, then braking as hard as it goes.
        Straight,
        /// On flat ground: from 30 m/s, braking as hard as it goes.
        Fast,
        /// On flat ground: swerving at part throttle.
        Slalom,
        /// Along a road of Gerach (hills, bends, crowned roads), on and off the pedals.
        Gerach,
    }

    /// Ben drives (`drive`) while Anna's game, over a link made by `link`, watches: how
    /// far off it draws his car (see `Bounce`).
    fn watched<L: link::Link + 'static>(
        drive: Drive,
        link: impl FnOnce(link::Loopback) -> L,
    ) -> Bounce {
        watched_as(drive, link, false)
    }

    /// The same, Anna's game driving his car on itself if `driven_here` (see `remote`),
    /// else carrying it on by dead reckoning.
    fn watched_as<L: link::Link + 'static>(
        drive: Drive,
        link: impl FnOnce(link::Loopback) -> L,
        driven_here: bool,
    ) -> Bounce {
        let listener = LoopbackListener::default();
        let terrain = match drive {
            Drive::Gerach => Terrain::baked(),
            _ => Terrain::flat(),
        };
        let (start, yaw) = match drive {
            Drive::Gerach => terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0],
            _ => (Vec2::ZERO, 0.0),
        };
        let mut server = app_on(terrain.clone());
        let mut with = Server::new(listener.clone());
        with.trust_placements = true;
        server.add_plugins(ServerPlugin).insert_resource(with);
        // Anna stands 12 m to the side.
        let side = start + Vec2::new(yaw.cos(), -yaw.sin()) * 12.0;
        let mut anna = player_facing(
            link(listener.connect()),
            "Anna",
            (side, yaw),
            terrain.clone(),
        );
        if driven_here {
            anna.insert_resource(remote::DrivenHere(remote::NEAREST));
        }
        let mut ben = player_facing(listener.connect(), "Ben", (start, yaw), terrain.clone());
        teleport(&mut ben, |car| {
            let engine = car.setup.engine.clone();
            car.drivetrain.shift_to(&engine, 1)
        });
        run(&mut [&mut server, &mut anna, &mut ben], 240);
        if drive == Drive::Fast {
            teleport(&mut ben, |car| {
                let engine = car.setup.engine.clone();
                car.drivetrain.shift_to(&engine, 4);
                car.body.velocity = car.body.rotation * Vec3::NEG_Z * 30.0;
            });
        }
        let trace = std::env::var("BOUNCE_TRACE").is_ok();
        let mut truth: Vec<Posed> = Vec::new();
        let mut drawn: Vec<(usize, Posed)> = Vec::new();
        let mut looks = None;
        let mut bounce = Bounce::default();
        let frames = match drive {
            Drive::Straight => 270,
            Drive::Fast => 330,
            Drive::Slalom => 420,
            Drive::Gerach => 480,
        };
        let (mut braking, mut aim) = (false, start);
        let settled = anna.world().resource::<remote::Cost>().all;
        for frame in 0..frames {
            let t = frame as f32 * FRAME as f32;
            let (throttle, brake, steer) = match drive {
                Drive::Straight if frame < 150 => (1.0, 0.0, 0.0),
                Drive::Straight => (0.0, 1.0, 0.0),
                Drive::Fast if frame < 90 => (0.5, 0.0, 0.0),
                Drive::Fast => (0.0, 1.0, 0.0),
                Drive::Slalom => (0.6, 0.0, if t < 2.0 { 0.0 } else { 0.25 * (t * 3.0).sin() }),
                Drive::Gerach => {
                    // Flat out to 20 m/s, hard on the brake down to 9, and again; aiming
                    // at the road 12 m ahead.
                    let car = car(&mut ben);
                    let speed = car.forward_speed();
                    braking = if braking { speed > 9.0 } else { speed > 20.0 };
                    let forward = (car.body.rotation * Vec3::NEG_Z).xz().normalize_or_zero();
                    let at = car.body.position.xz();
                    if frame % 6 == 0 {
                        let ahead = at + 12.0 * forward;
                        aim = (terrain.drive_spot(ahead, forward)).map_or(ahead, |(spot, _)| spot);
                    }
                    let to = (aim - at).normalize_or_zero();
                    let steer = -(2.0 * forward.perp_dot(to)).clamp(-1.0, 1.0);
                    if braking {
                        (0.0, 0.8, steer)
                    } else {
                        (1.0, 0.0, steer)
                    }
                }
            };
            let mut wheel = ben.world_mut().resource_mut::<crate::input::WheelInput>();
            (wheel.throttle, wheel.brake, wheel.steer) = (Some(throttle), Some(brake), Some(steer));
            server.update();
            let mut peers = server.world_mut().query::<&super::server::Peer>();
            let state = (peers.iter(server.world()))
                .find(|peer| peer.name.as_deref() == Some("Ben"))
                .and_then(|peer| peer.state)
                .expect("Ben's car on the server");
            truth.push((state.time, state.position, state.rotation, state.motion));
            anna.update();
            ben.update();
            let mut remote = anna
                .world_mut()
                .query::<(&RemoteCar, &Tag, &Transform, &Motion, &Looks)>();
            if let Some((car, _, at, motion, its)) =
                (remote.iter(anna.world())).find(|(_, tag, ..)| tag.0 == "Ben")
            {
                looks = Some(its.clone());
                bounce.ahead += car.shown_at() - car.latest().unwrap().time;
                drawn.push((
                    frame,
                    (car.shown_at(), at.translation, at.rotation, *motion),
                ));
            }
        }
        let looks = looks.expect("Ben's car in Anna's game");
        bounce.ahead /= drawn.len() as f64;
        if driven_here {
            let (steps, time, loaded, agreed) = anna.world().resource::<remote::Cost>().all;
            let (steps, time) = (steps - settled.0, time - settled.1);
            let each = time.as_secs_f64() * 1e6 / steps.max(1) as f64;
            bounce.driven = Some((steps, each, loaded - settled.2, agreed - settled.3));
        }
        let wider = |range: &mut (f32, f32), value: f32| {
            *range = (range.0.min(value), range.1.max(value));
        };
        let over = |p: Vec3| p.y - terrain.ground(p.x, p.z, p.y + 0.3).height;
        for (frame, shown) in &drawn {
            let Some(w) = (truth.windows(2)).find(|w| w[0].0 <= shown.0 && shown.0 <= w[1].0)
            else {
                continue;
            };
            let u = ((shown.0 - w[0].0) / (w[1].0 - w[0].0)) as f32;
            let mut motion = w[0].3;
            for (wheel, to) in motion.wheels.iter_mut().zip(&w[1].3.wheels) {
                wheel.theta += (to.theta - wheel.theta) * u;
                wheel.steer += (to.steer - wheel.steer) * u;
            }
            let real: Posed = (
                shown.0,
                w[0].1.lerp(w[1].1, u),
                w[0].2.slerp(w[1].2, u),
                motion,
            );
            let (ours, theirs) = (pitch_roll(shown.2), pitch_roll(real.2));
            let height = shown.1.y - real.1.y;
            wider(&mut bounce.height, height);
            wider(&mut bounce.pitch, ours.0 - theirs.0);
            wider(&mut bounce.roll, ours.1 - theirs.1);
            // (Not where the test put the car at speed.)
            if *frame >= 30 {
                bounce.place = bounce.place.max(shown.1.xz().distance(real.1.xz()));
            }
            let mut lowest = (0.0f32, 0.0f32);
            for (ours, theirs) in tires(&looks, shown).iter().zip(tires(&looks, &real)) {
                wider(&mut bounce.tires, ours.y - theirs.y);
                wider(&mut bounce.over, over(*ours));
                wider(&mut bounce.truly_over, over(theirs));
                wider(&mut lowest, over(*ours));
            }
            bounce.frames += 1;
            if trace {
                println!(
                    "{frame} {:.3} y {:+.4} pitch {:+.3} (true {:+.3}) roll {:+.3} (true {:+.3}) \
                     over {:+.4} {:+.4} speed {:.1}",
                    shown.0,
                    height,
                    ours.0 - theirs.0,
                    theirs.0,
                    ours.1 - theirs.1,
                    theirs.1,
                    lowest.0,
                    lowest.1,
                    (w[1].1 - w[0].1).length() / (w[1].0 - w[0].0) as f32,
                );
            }
        }
        bounce
    }

    /// A car someone else drives is drawn on the ground through a hard launch, hard
    /// braking and a slalom, its body neither hopping nor diving into the road (carried on
    /// as it pitched, it dove 10 cm and its tires 17 cm when braking, 100 ms from the
    /// server; found by the user watching AI drivers).
    #[test]
    fn a_watched_car_doesnt_bounce() {
        for (name, drive, most) in [
            ("a launch and braking", Drive::Straight, 0.015),
            ("braking from 30 m/s", Drive::Fast, 0.015),
            ("a slalom", Drive::Slalom, 0.015),
        ] {
            let bounce = watched(drive, |link| Slow::new(link, 6));
            bounce.print(&format!("{name}, 100 ms each way"));
            assert!(
                bounce.frames > 200,
                "{name}: {} frames compared",
                bounce.frames
            );
            for (what, (least, highest)) in [
                ("height", bounce.height),
                ("tires", bounce.tires),
                (
                    "clearance",
                    (
                        bounce.over.0 - bounce.truly_over.0,
                        bounce.over.1 - bounce.truly_over.1,
                    ),
                ),
            ] {
                assert!(
                    least > -most && highest < most,
                    "{name}: {what} {least:+.3}..{highest:+.3} m off"
                );
            }
        }
    }

    /// Driven on by the watcher's game itself (`remote`, the "Other cars' motion"
    /// setting), a car's body moves as the server's does, not late: alone it's within
    /// half a degree through a launch and hard braking (dead reckoned 1.3° behind), on
    /// the ground and in its place.
    #[test]
    fn a_car_driven_on_here_moves_as_the_servers_does() {
        let bounce = watched_as(Drive::Straight, |link| link, true);
        bounce.print("a launch and braking, local, driven on here");
        let (steps, _, loaded, agreed) = bounce.driven.unwrap();
        assert!(bounce.frames > 200, "{} frames compared", bounce.frames);
        // A step a step of the game's own (120 a second), and few states to load: where
        // the copy agrees with the server's car it drives on.
        let seconds = bounce.frames as f64 * FRAME;
        assert!(
            (100.0..160.0).contains(&(steps as f64 / seconds)),
            "{steps} steps in {seconds} s"
        );
        assert!(
            loaded >= 1 && agreed > loaded,
            "{loaded} loaded, {agreed} agreed"
        );
        let within = |(least, most): (f32, f32), bound: f32| least > -bound && most < bound;
        assert!(within(bounce.pitch, 0.5), "pitch {:?}", bounce.pitch);
        assert!(within(bounce.tires, 0.01), "tires {:?}", bounce.tires);
        assert!(within(bounce.height, 0.01), "height {:?}", bounce.height);
        assert!(bounce.place < 0.05, "{} m from its place", bounce.place);
        // 100 ms from the server each way it can't know the driver braked for a quarter
        // of a second: still on the ground.
        let bounce = watched_as(Drive::Straight, |link| Slow::new(link, 6), true);
        bounce.print("a launch and braking, 100 ms each way, driven on here");
        assert!(bounce.driven.unwrap().0 > 0);
        assert!(within(bounce.tires, 0.02), "tires {:?}", bounce.tires);
    }

    /// Only cars that show a name are sent whole (a server without name tags tells
    /// nobody which cars are players': they can hide in traffic), and only to a game that
    /// asks; the others are dead reckoned as ever.
    #[test]
    fn cars_are_driven_on_here_only_if_asked_and_named() {
        let driven = |tags: bool, asked: bool| {
            let listener = LoopbackListener::default();
            let mut server = app();
            let mut with = Server::new(listener.clone()).with_name_tags(tags);
            with.trust_placements = true;
            server.add_plugins(ServerPlugin).insert_resource(with);
            let mut anna = player(&listener, "Anna", 0.0);
            if asked {
                anna.insert_resource(remote::DrivenHere(remote::NEAREST));
            }
            let mut ben = driver_at(&listener, "Ben", Vec2::new(10.0, 0.0));
            (ben.world_mut().resource_mut::<crate::input::WheelInput>()).throttle = Some(0.3);
            run(&mut [&mut server, &mut anna, &mut ben], 200);
            assert_eq!(remote(&mut anna).len(), 1, "Ben's car in Anna's game");
            let steps = anna.world().resource::<remote::Cost>().all.0;
            // Switched off, the cars go back to dead reckoning and the server stops
            // sending them whole.
            anna.insert_resource(remote::DrivenHere(0));
            run(&mut [&mut server, &mut anna, &mut ben], 60);
            let then = anna.world().resource::<remote::Cost>().all.0;
            run(&mut [&mut server, &mut anna, &mut ben], 60);
            let after = anna.world().resource::<remote::Cost>().all.0;
            assert_eq!(then, after, "driven on though switched off");
            steps
        };
        assert!(driven(true, true) > 100);
        assert_eq!(driven(true, false), 0);
        assert_eq!(driven(false, true), 0);
    }

    /// The same along a road of Gerach: over hills and crowned roads, the tires are drawn
    /// on the ground as the server's car's are.
    #[test]
    fn a_watched_car_is_drawn_on_the_ground_it_drives_over() {
        let bounce = watched(Drive::Gerach, |link| Slow::new(link, 6));
        bounce.print("Gerach, 100 ms each way");
        assert!(bounce.frames > 300, "{} frames compared", bounce.frames);
        let (over, truly) = (bounce.over, bounce.truly_over);
        assert!(
            over.0 > truly.0 - 0.03 && over.1 < truly.1 + 0.03,
            "tires {:+.3}..{:+.3} m over the ground, truly {:+.3}..{:+.3}",
            over.0,
            over.1,
            truly.0,
            truly.1
        );
    }

    /// Prints how far off a watched car is drawn (see `Bounce`) for each drive over each
    /// kind of link: `cargo test how_far_off_a_watched_car_is_drawn -- --ignored
    /// --nocapture` (`BOUNCE_TRACE=1` for every frame).
    #[test]
    #[ignore]
    fn how_far_off_a_watched_car_is_drawn() {
        for (name, drive) in [
            ("a launch and braking", Drive::Straight),
            ("braking from 30 m/s", Drive::Fast),
            ("a slalom", Drive::Slalom),
            ("Gerach", Drive::Gerach),
        ] {
            for driven in [false, true] {
                let how = if driven {
                    "driven on here"
                } else {
                    "dead reckoned"
                };
                watched_as(drive, |link| link, driven).print(&format!("{name}, local, {how}"));
                watched_as(drive, |link| Slow::new(link, 3), driven)
                    .print(&format!("{name}, 50 ms each way, {how}"));
                watched_as(drive, |link| Slow::new(link, 6), driven)
                    .print(&format!("{name}, 100 ms each way, {how}"));
                watched_as(drive, Flaky::new, driven).print(&format!("{name}, bad wifi, {how}"));
            }
        }
    }

    /// A drag strip on the flat ground: its marker at the origin, the start line 30 m
    /// north of it, the strip 7 m wide and straight north.
    fn drag_event() -> crate::events::Event {
        use crate::events::drag::{QUARTER, SHUTDOWN, Strip};
        let start = Vec2::new(0.0, -30.0);
        crate::events::Event {
            kind: crate::events::EventKind::Drag,
            name: "Strip".into(),
            at: Vec2::ZERO,
            routes: Vec::new(),
            escapes: Vec::new(),
            start: Some((start, 0.0)),
            strip: Some(Strip {
                line: vec![start, start - Vec2::Y * (QUARTER + SHUTDOWN)],
                width: 7.0,
            }),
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
                    event: drag_event(),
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
        while front < to {
            front = (front + 8.0).min(to);
            teleport(all[who], |car| {
                let (p, _) = strip.stage(lane, car.setup.front_z + front + 0.3);
                car.body.position = Vec3::new(p.x, car.body.position.y, p.y);
                car.body.velocity = Vec3::NEG_Z * 20.0;
            });
            run(all, 3);
        }
        // (Stopped past the line.)
        teleport(all[who], |car| car.body.velocity = Vec3::ZERO);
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
}
