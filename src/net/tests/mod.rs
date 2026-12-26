//! The network's tests: the harness (apps for a server and players on a loopback link,
//! stepped by hand) here, the tests by area in the submodules.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use super::bakes::Baking;
use super::client::{RemoteCar, Tag};
use super::link::LoopbackListener;
use super::*;
use crate::car::{Car, CarSetup};
use crate::looks::{Looks, Motion};
use crate::physics::engine::hardware::EngineHardware;
use crate::terrain::{Spawn, Terrain};

#[cfg(not(target_arch = "wasm32"))]
mod accounts;
mod adjust;
mod authority;
mod bakes;
mod drag;
mod events;
mod fit;
mod hunt;
mod infected;
mod laptop;
#[cfg(not(target_arch = "wasm32"))]
mod leaving;
mod links;
mod logs;
#[cfg(not(target_arch = "wasm32"))]
mod pending;
#[cfg(not(target_arch = "wasm32"))]
mod players;
mod race;
mod shops;
#[cfg(not(target_arch = "wasm32"))]
mod streaming;
mod travel;
mod watching;
mod world;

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

/// The trim with `id` in the built-in catalogue, by its place.
fn trim(id: &str) -> u16 {
    (crate::catalogue::builtin().trims.iter())
        .position(|trim| trim.id == id)
        .unwrap() as u16
}

/// `server` on the catalogue with parts for hardware the factory doesn't fit
/// (`catalogue::with_every_variant`), set before it runs.
fn every_variant(server: &mut App) {
    server.insert_resource(crate::catalogue::Current(
        crate::catalogue::with_every_variant(),
    ));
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

/// Where a test puts a player's car and what it changes on it, done on the server's car
/// as the server itself moves one (`Shadow::put`, `Shadow::change`), handed over by `run`
/// once the server has let the player in (the changes once it has their car). Their
/// game takes the car up as moved, as any the server moved.
#[derive(Resource, Default)]
struct Placing {
    /// Where the car starts: as on an event round's grid (engine started, brake off).
    start: Option<Vec2>,
    yaw: f32,
    changes: Vec<Change>,
}

/// A change `teleport` asks.
type Change = Box<dyn FnOnce(&mut Car) + Send + Sync>;

impl Placing {
    /// The car starting at `at` (map x, z) facing `yaw`.
    fn at(at: Vec2, yaw: f32) -> Self {
        Self {
            start: Some(at),
            yaw,
            changes: Vec::new(),
        }
    }
}

/// Changes a player's car by hand (`change`), on the server (see `Placing`): their game
/// has it changed only after the next `run`'s frame or two.
fn teleport(app: &mut App, change: impl FnOnce(&mut Car) + Send + Sync + 'static) {
    (app.world_mut().resource_mut::<Placing>().changes).push(Box::new(change));
}

/// Hands what test players' `Placing` asks to the server's car (`apps[at]`).
fn place(apps: &mut [&mut App], at: usize) {
    let mut asked = Vec::new();
    for (i, app) in apps.iter_mut().enumerate() {
        if let Some(player) = joined(app)
            && let Some(mut placing) = app.world_mut().get_resource_mut::<Placing>()
            && (placing.start.is_some() || !placing.changes.is_empty())
        {
            let start = placing.start.take().map(|start| (start, placing.yaw));
            asked.push((i, player, start, std::mem::take(&mut placing.changes)));
        }
    }
    let mut left = Vec::new();
    apps[at]
        .world_mut()
        .resource_scope(|world, terrain: Mut<Terrain>| {
            let mut peers = world.query::<&mut server::Peer>();
            for (i, player, start, changes) in asked {
                let Some(mut peer) = peers.iter_mut(world).find(|peer| peer.id == player) else {
                    left.push((i, changes));
                    continue;
                };
                if let Some((at, yaw)) = start {
                    let spot = shadow::Spot {
                        at,
                        yaw,
                        parked: false,
                        hold: 0.0,
                        start: true,
                    };
                    peer.shadow.put(&terrain, spot);
                }
                if peer.shadow.latest().is_none() {
                    left.push((i, changes));
                    continue;
                }
                for change in changes {
                    peer.shadow.change(change);
                }
            }
        });
    for (i, mut changes) in left {
        let mut placing = apps[i].world_mut().resource_mut::<Placing>();
        changes.append(&mut placing.changes);
        placing.changes = changes;
    }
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
    let connection = Connection::new(link, name, &terrain);
    let mut app = app_on(terrain);
    app.add_systems(Update, crate::looks::show_cars)
        .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
        .init_resource::<crate::input::WheelInput>()
        .insert_resource(Placing::at(at, yaw))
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
        hand_over(apps);
        for app in apps.iter_mut() {
            app.update();
        }
        see_rounds(apps);
    }
}

/// The player a test app is, once joined.
fn joined(app: &App) -> Option<protocol::PlayerId> {
    match app.world().get_resource::<Connection>()?.status {
        Status::Joined { you } => Some(you),
        _ => None,
    }
}

/// What a test player asks of the events besides going in and out (the host's
/// settings, starting, ...: what their menus' acts ask, `events::views::act_of`), handed
/// to the server by `run` as if a menu had asked it.
#[derive(Resource, Default)]
struct Asked(Vec<crate::events::round::Action>);

/// The round a test player is in, as the server has it after the latest frame (`run`).
#[derive(Resource, Default)]
struct InRound(Option<crate::events::round::Round>);

/// Hands what test players asked (`Asked`, `Placing`) to the server among the apps.
fn hand_over(apps: &mut [&mut App]) {
    let Some(at) = (apps.iter()).position(|app| app.world().contains_resource::<Server>()) else {
        return;
    };
    place(apps, at);
    let mut asked = Vec::new();
    for app in apps.iter_mut() {
        if let Some(player) = joined(app)
            && let Some(mut actions) = app.world_mut().get_resource_mut::<Asked>()
        {
            asked.extend(actions.0.drain(..).map(|action| (player, action)));
        }
    }
    for (player, action) in asked {
        let message = crate::events::rounds::EventAction { player, action };
        apps[at].world_mut().write_message(message);
    }
}

/// Tells each test player the round they're in, as the server has it (`InRound`).
fn see_rounds(apps: &mut [&mut App]) {
    let Some(at) = (apps.iter()).position(|app| app.world().contains_resource::<Server>()) else {
        return;
    };
    let rounds: Vec<crate::events::round::Round> = (apps[at].world())
        .resource::<crate::events::rounds::Rounds>()
        .iter()
        .cloned()
        .collect();
    for app in apps.iter_mut() {
        if let Some(player) = joined(app) {
            let round = rounds.iter().find(|round| round.players.contains(&player));
            app.insert_resource(InRound(round.cloned()));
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
            tag.map(|tag| tag.0.name.clone()),
        )
    })
    .collect()
}

fn connection(app: &App) -> &Connection {
    app.world().resource::<Connection>()
}

/// A server keeping accounts in a database of its own (a file, so the test can make
/// an account first): its path, and the server.
#[cfg(not(target_arch = "wasm32"))]
fn server_with_accounts(listener: &LoopbackListener, guests: bool) -> (std::path::PathBuf, App) {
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
    let accounts = crate::net::accounts::Accounts::open(&url, guests).unwrap();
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
    let car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
    let connection = Connection::login(listener.connect(), name, password, &terrain);
    let mut app = app_on(terrain);
    app.add_systems(Update, crate::looks::show_cars)
        .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
        .init_resource::<crate::input::WheelInput>()
        .init_resource::<Placing>()
        .insert_resource(connection);
    app.world_mut().spawn((
        Transform::default(),
        Looks::of(&car.setup),
        Motion::of(&car),
        car,
    ));
    app
}

/// How long the tests wait for the database (in real time) before giving up.
const DATABASE_WAIT: Duration = Duration::from_secs(60);

/// Runs until the player's joined or refused (the database answers on a thread of
/// its own), then a while longer.
#[cfg(not(target_arch = "wasm32"))]
fn log_in(server: &mut App, player: &mut App) -> Status {
    let started = std::time::Instant::now();
    loop {
        run(&mut [&mut *server, &mut *player], 1);
        if !matches!(connection(player).status, Status::Joining) {
            break;
        }
        assert!(started.elapsed() < DATABASE_WAIT, "never let in");
        std::thread::sleep(Duration::from_millis(2));
    }
    run(&mut [server, player], 60);
    connection(player).status.clone()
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
    let mut app = player_over(link, name, at, Terrain::flat());
    teleport(&mut app, move |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 1);
    });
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

/// What R does for `player` (their game), as the server has it.
fn rule(server: &App, player: &App) -> crate::car::ResetRule {
    let name = connection(player).name.clone();
    let world = server.world();
    let mut peers = world.try_query::<&crate::net::server::Peer>().unwrap();
    (peers.iter(world))
        .find(|peer| peer.name.as_deref() == Some(name.as_str()))
        .map(|peer| peer.shadow.rule)
        .expect("the player on the server")
}

/// Anna's car on the server, as it drives it.
fn on_server(server: &mut App, name: &str) -> Option<Vec3> {
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    (peers.iter(server.world()))
        .find(|peer| peer.name.as_deref() == Some(name))
        .and_then(|peer| Some(peer.shadow.car()?.body.position))
}

/// Enter held (never released, as test apps don't clear their input): a player stopped
/// on an event's marker chooses to go in.
fn choosing() -> ButtonInput<KeyCode> {
    let mut keys = ButtonInput::default();
    keys.press(KeyCode::Enter);
    keys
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
            keep: Vec::new(),
        }]);
    run(&mut [server, player], 20);
    assert_eq!(car(player).setup.engine.parts.ecu_def().id, id);
}

/// The AI drivers on the server: their players' numbers.
fn bots(server: &mut App) -> Vec<protocol::PlayerId> {
    (server.world_mut().query::<&server::Peer>())
        .iter(server.world())
        .filter(|peer| peer.bot.is_some())
        .map(|peer| peer.id)
        .collect()
}

/// The server with a shop of `kind` where players start.
fn with_shop(server: &mut App, kind: crate::shops::ShopKind) {
    let shop = crate::shops::Shop {
        kind,
        name: "Shop".to_string(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: Vec::new(),
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
}

/// The driven car repainted (as the paint shop does), in the paint shops' next paint.
fn repaint(player: &mut App) -> crate::chassis::CarBuild {
    set_build(player, |build| {
        let paints = build.catalogue.shop_paints();
        build.paint = *paints.iter().find(|&&p| p != build.paint).unwrap();
    })
}

/// The round a player is in, as the server had it after the latest frame.
fn round(app: &App) -> Option<crate::events::round::Round> {
    app.world().get_resource::<InRound>()?.0.clone()
}

/// The event view's menu a player is shown, as their game has it.
fn menu(app: &App) -> Option<crate::events::view::Menu> {
    connection(app).view.as_ref()?.menu.clone()
}

/// The row labelled `label` in the menu a player is shown (in submenus too).
fn row(app: &App, label: &str) -> Option<crate::events::view::Row> {
    use crate::events::view::{Row, RowKind};
    fn find(rows: &[Row], label: &str) -> Option<Row> {
        rows.iter().find_map(|row| match &row.kind {
            RowKind::Button { label: l, .. }
            | RowKind::Toggle { label: l, .. }
            | RowKind::Choice { label: l, .. }
            | RowKind::Slider { label: l, .. }
                if l == label =>
            {
                Some(row.clone())
            }
            RowKind::Submenu { rows, .. } => find(rows, label),
            _ => None,
        })
    }
    find(&menu(app)?.rows, label)
}

/// A player does `act` to the row labelled `label` of the menu they're shown, as their
/// game does (`Connection::menu_act`).
fn menu_act(app: &mut App, label: &str, act: crate::events::view::Act) {
    let menu = menu(app).expect("a menu");
    let row = row(app, label).unwrap_or_else(|| panic!("no row {label:?} in {menu:?}"));
    assert!(row.enabled, "{label:?} is greyed out");
    let mut connection = app.world_mut().resource_mut::<Connection>();
    connection.menu_act(menu.id, menu.rev, row.id, act);
}

/// A player presses the button labelled `label` in the menu they're shown.
fn press(app: &mut App, label: &str) {
    menu_act(app, label, crate::events::view::Act::Press);
}

/// A player asks something of the events: going in and out as their game does
/// (`Connection::enter_event`, `leave_event`), anything else handed to the server by
/// `run` as their menus' acts would ask it (`Asked`).
fn act(app: &mut App, action: crate::events::round::Action) {
    use crate::events::round::Action;
    let world = app.world_mut();
    match action {
        Action::Enter(event) => world.resource_mut::<Connection>().enter_event(event),
        Action::Leave => world.resource_mut::<Connection>().leave_event(),
        action => world.get_resource_or_init::<Asked>().0.push(action),
    }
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
