//! Headless screenshots for `tools/dev/shot.sh` (the `shot` feature, native only): env
//! vars set up the car, camera, keys and clicks, and save the frame given to a PNG.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

pub struct ShotPlugin;
impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("SHOT").is_ok() {
            // Everything drawn as of the last step, not carried on to the frame's time
            // (`car::Ahead`), so a shot shows the same whatever the frames' overstep;
            // `AHEAD=1` draws as the game does.
            let off = std::env::var("AHEAD").as_deref() != Ok("1");
            app.insert_resource(crate::car::Ahead::switched(off));
            app.add_systems(PreUpdate, shot.after(bevy::input::InputSystems));
            app.add_systems(PreUpdate, click::<false>.before(bevy::input::InputSystems));
            app.add_systems(
                PostUpdate,
                // (Before the sky's dome follows the camera, or it stays where the chase
                // camera was and shows as a ball from outside.)
                map_cam
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(crate::sky::FollowCamera),
            );
            // Before the car gets its meshes, which would be added to a despawned car.
            app.add_systems(
                PreUpdate,
                (pick_car, dress, park, line_up, place_car).chain(),
            );
            app.add_systems(
                PreUpdate,
                (start_online, say, topple, drain, pop, look, logs),
            );
            app.add_systems(
                PreUpdate,
                (preset, buildings_detail, water_detail, settings).chain(),
            );
            app.add_systems(PreUpdate, (time_of_day, sky_weather));
            app.add_systems(
                Last,
                (
                    frame_times,
                    smoke,
                    census,
                    slow_frames,
                    meshes_changed,
                    meshes_visible,
                ),
            );
            app.add_systems(First, frame_start);
            app.add_systems(PreUpdate, drive.after(place_car));
            app.add_systems(PreUpdate, rejoin);
            app.add_systems(Last, bind_log);
            app.add_systems(Startup, lookouts);
            app.add_systems(PreUpdate, taps.before(bevy::input::InputSystems));
            app.add_systems(
                Update,
                (ghost.after(crate::shops::arrive)).in_set(crate::net::client::Wishing),
            );
            // STEP="seconds[,seconds@frame…]": every frame moves the game on by exactly that
            // (lavapipe's few frames a second otherwise make it run on in jumps of up to
            // 0.25 s), from that frame on by the next (e.g. `0.03,0.25@120`: a long wait).
            if let Ok(step) = std::env::var("STEP") {
                let first = step.split(',').next().unwrap();
                let step: f64 = first.parse().unwrap();
                app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                    std::time::Duration::from_secs_f64(step),
                ))
                // Before bevy's time update, so a later step takes hold at its frame
                // whatever else the shot adds to `First`.
                .add_systems(First, steps.before(bevy::time::TimeSystems));
            }
            app.add_systems(
                PostUpdate,
                car_cam
                    .after(map_cam)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(crate::sky::FollowCamera),
            );
            app.add_systems(
                PostUpdate,
                heli_cam
                    .after(car_cam)
                    .before(crate::name_tags::PlaceTags)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(crate::sky::FollowCamera),
            );
            app.add_systems(
                PostUpdate,
                traffic_cam
                    .after(car_cam)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(crate::sky::FollowCamera),
            );
            app.add_systems(
                PostUpdate,
                train_cam
                    .after(traffic_cam)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(crate::sky::FollowCamera),
            );
            app.add_systems(
                PostUpdate,
                proxy_cam
                    .after(traffic_cam)
                    .before(crate::name_tags::PlaceTags)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(crate::sky::FollowCamera),
            );
        }
    }
}

/// TAPS="ArrowDown@100;Enter@110;Escape@120": taps those keys at those frames as window
/// key events, which egui reads too (`EDITKEYS` and the keys argument only press the
/// game's `ButtonInput`). `ArrowDown*3@100` taps it three times, a frame apart each;
/// `ArrowDown~60@100` holds it down 60 frames.
fn taps(
    mut frame: Local<u32>,
    windows: Query<Entity, With<bevy::window::PrimaryWindow>>,
    mut events: MessageWriter<bevy::input::keyboard::KeyboardInput>,
) {
    use bevy::input::keyboard::{Key, KeyboardInput};
    *frame += 1;
    let (Ok(spec), Ok(window)) = (std::env::var("TAPS"), windows.single()) else {
        return;
    };
    for one in spec.split(';') {
        let (name, at) = one.split_once('@').unwrap();
        let (name, times) = name
            .split_once('*')
            .map_or((name, 1), |(n, t)| (n, t.parse().unwrap()));
        let (name, held) =
            (name.split_once('~')).map_or((name, 1), |(n, held)| (n, held.parse().unwrap()));
        let at: u32 = at.parse().unwrap();
        let (code, logical) = match name {
            "ArrowUp" => (KeyCode::ArrowUp, Key::ArrowUp),
            "ArrowDown" => (KeyCode::ArrowDown, Key::ArrowDown),
            "ArrowLeft" => (KeyCode::ArrowLeft, Key::ArrowLeft),
            "ArrowRight" => (KeyCode::ArrowRight, Key::ArrowRight),
            "Enter" => (KeyCode::Enter, Key::Enter),
            "Escape" => (KeyCode::Escape, Key::Escape),
            "Space" => (KeyCode::Space, Key::Space),
            "Tab" => (KeyCode::Tab, Key::Tab),
            "KeyI" => (KeyCode::KeyI, Key::Character("i".into())),
            "KeyT" => (KeyCode::KeyT, Key::Character("t".into())),
            "KeyE" => (KeyCode::KeyE, Key::Character("e".into())),
            "KeyQ" => (KeyCode::KeyQ, Key::Character("q".into())),
            "KeyM" => (KeyCode::KeyM, Key::Character("m".into())),
            "KeyR" => (KeyCode::KeyR, Key::Character("r".into())),
            "Comma" => (KeyCode::Comma, Key::Character(",".into())),
            "Period" => (KeyCode::Period, Key::Character(".".into())),
            "Slash" => (KeyCode::Slash, Key::Character("-".into())),
            "Backslash" => (KeyCode::Backslash, Key::Character("#".into())),
            "Equal" => (KeyCode::Equal, Key::Character("=".into())),
            other => panic!("TAPS: unknown key {other}"),
        };
        for t in 0..times {
            let pressed = at + 2 * t;
            let state = if *frame == pressed {
                bevy::input::ButtonState::Pressed
            } else if *frame == pressed + held {
                bevy::input::ButtonState::Released
            } else {
                continue;
            };
            events.write(KeyboardInput {
                key_code: code,
                logical_key: logical.clone(),
                state,
                text: None,
                repeat: false,
                window,
            });
        }
    }
}

/// SAY="text@frame[;text@frame…]": writes that in the chat at that frame (on a server).
fn say(mut frame: Local<u32>, connection: Option<ResMut<crate::net::Connection>>) {
    *frame += 1;
    let (Ok(spec), Some(mut connection)) = (std::env::var("SAY"), connection) else {
        return;
    };
    for item in spec.split(';') {
        if let Some((text, at)) = item.rsplit_once('@')
            && at.parse() == Ok(*frame)
        {
            connection.write(text);
        }
    }
}

/// ECU logs (`logs`): `ECU="id@frame;id@frame"` asks the server to fit those parts (an ECU,
/// injectors, a knock sensor: each into the first slot of its kind, at a shop that sells
/// it: `PLACE` the car there); `LOGS="start@F;stop@F;save=note@F;view=N@F;dyno@F;
/// dynostop@F;up@F;delete=N@F;spark=D@F;cams=D@F"` starts and stops a log of the car, saves it with a note, opens the N-th
/// newest saved log in the viewer (`view=dyno-N` as from the dyno's room), starts and
/// stops a log of the runs in the dyno's room, shifts up, deletes the N-th newest log,
/// advances the spark maps of the dyno's copy D degrees, applies the intake cam advanced
/// D degrees to the dyno's copy (as the Cams page's "Apply": the egui sliders don't take
/// arrows in shots).
#[allow(clippy::too_many_arguments)]
fn logs(
    mut frame: Local<u32>,
    connection: Option<ResMut<crate::net::Connection>>,
    cars: Query<&crate::car::Car>,
    mut viewer: ResMut<crate::logs::view::Viewer>,
    mut dyno_log: ResMut<crate::logs::view::DynoLog>,
    mut dyno: ResMut<crate::dyno::DynoView>,
    mut presses: ResMut<crate::input::MenuPresses>,
) {
    use crate::logs::LogAsk;
    use crate::net::protocol::ToServer;
    *frame += 1;
    let Some(mut connection) = connection else {
        return;
    };
    let due = |spec: &str| -> Vec<String> {
        spec.split(';')
            .filter_map(|item| item.rsplit_once('@'))
            .filter(|(_, at)| at.parse() == Ok(*frame))
            .map(|(what, _)| what.to_string())
            .collect()
    };
    if let Ok(spec) = std::env::var("ECU")
        && let Ok(car) = cars.single()
    {
        for id in due(&spec) {
            let catalogue = &car.setup.build.catalogue;
            let def =
                crate::items::by_id(catalogue, &id).unwrap_or_else(|| panic!("ECU: no part {id}"));
            let kind = catalogue.defs[def].kind;
            let slot = crate::fitting::path_of(catalogue, &car.setup.car, kind)
                .unwrap_or_else(|| panic!("ECU: no slot for {id}"));
            connection.work(vec![crate::fitting::Work::Fit {
                slots: vec![slot],
                supply: crate::fitting::Supply::Part {
                    def: def as u16,
                    variant: 0,
                    paint: 0,
                },
                keep: Vec::new(),
            }]);
        }
    }
    let Ok(spec) = std::env::var("LOGS") else {
        return;
    };
    for what in due(&spec) {
        let (what, arg) = what.split_once('=').unwrap_or((&what, ""));
        match what {
            "start" => connection.say(&ToServer::Log(LogAsk::Start { tune: None })),
            "stop" => connection.say(&ToServer::Log(LogAsk::Stop)),
            "save" => connection.say(&ToServer::Log(LogAsk::Save { note: arg.into() })),
            "view" => {
                let (from_dyno, n) = match arg.strip_prefix("dyno-") {
                    Some(n) => (true, n),
                    None => (false, arg),
                };
                viewer.show(from_dyno);
                let saved = &connection.logging.saved;
                let n: usize = n.parse().unwrap();
                if let Some(log) = saved.iter().rev().nth(n).cloned() {
                    viewer.open_log(&mut connection, log);
                }
            }
            "dyno" => {
                if let Some((car, _)) = dyno.on_rollers() {
                    dyno_log.recorder = crate::logs::Recorder::start(car);
                }
            }
            "dynostop" => dyno_log.stop = true,
            "spark" => {
                let degrees: f32 = arg.parse().unwrap();
                if let Some(car) = dyno.car_mut() {
                    let ecu = &mut car.setup.engine.build.ecu;
                    for table in [&mut ecu.spark, &mut ecu.cams.spark] {
                        let values = table.values().iter().map(|v| v + degrees).collect();
                        let axes = table.axes().to_vec();
                        *table =
                            crate::physics::engine::table::Table::from_parts(axes, values).unwrap();
                    }
                }
            }
            "cams" => {
                let degrees: f32 = arg.parse().unwrap();
                if let Some((car, _)) = dyno.on_rollers() {
                    let mut parts = car.setup.engine.parts.clone();
                    parts.intake_timing = degrees;
                    dyno.try_parts(parts);
                }
            }
            "up" => presses.press(crate::input::Action::ShiftUp),
            "delete" => {
                let n: usize = arg.parse().unwrap();
                if let Some(log) = connection.logging.saved.iter().rev().nth(n) {
                    let id = log.id;
                    connection.say(&ToServer::Log(LogAsk::Delete { id }));
                }
            }
            other => panic!("LOGS: unknown {other}"),
        }
    }
}

/// The controls screen is closed unless INTRO=1, the start menu unless MENU=1;
/// JOIN="address" joins that server as NAME (or "Shot", with PASSWORD if it's an
/// account) at once, as the start menu's "Join server" does: the server gives the car,
/// and its map streams from its map URL. `shot.sh` starts a server of its own and sets
/// `JOIN` to it unless given one.
fn start_online(
    mut commands: Commands,
    mut done: Local<bool>,
    menu: Option<ResMut<crate::online::Menu>>,
    intro: Option<ResMut<crate::help::Intro>>,
) {
    let Some(mut menu) = menu else {
        return;
    };
    if std::mem::replace(&mut *done, true) {
        return;
    }
    if let Some(mut intro) = intro
        && std::env::var("INTRO").is_err()
    {
        intro.open = false;
    }
    if std::env::var("MENU").is_err() {
        menu.open = false;
        join(&mut commands);
    }
}

/// Joins the server `JOIN` names (see `start_online`).
fn join(commands: &mut Commands) {
    let Ok(address) = std::env::var("JOIN") else {
        warn!("Shot: no JOIN, so no server (shot.sh starts one)");
        return;
    };
    let name = std::env::var("NAME").unwrap_or_else(|_| "Shot".into());
    let link = crate::net::connect(&address);
    let password = std::env::var("PASSWORD").unwrap_or_default();
    let connection = crate::net::Connection::join(link, &name, &password, &address);
    commands.insert_resource(connection);
}

/// LEAVE="leave,join[;leave,join…]": leaves the server at the first frame (as the central
/// menu's Quit does) and joins it (`JOIN`) again at the second.
fn rejoin(
    mut commands: Commands,
    mut frame: Local<u32>,
    menu: Option<ResMut<crate::online::Menu>>,
) {
    let (Ok(spec), Some(mut menu)) = (std::env::var("LEAVE"), menu) else {
        return;
    };
    *frame += 1;
    for pair in spec.split(';') {
        let (leave, join_at) = pair.split_once(',').expect("LEAVE: leave,join");
        if *frame == leave.parse::<u32>().unwrap() {
            info!("Shot: leaving at frame {}", *frame);
            crate::net::client::leave(&mut commands);
        }
        if *frame == join_at.parse::<u32>().unwrap() {
            menu.open = false;
            join(&mut commands);
        }
    }
}

/// The places a shot looks at or puts the car (`PLACE`, `EYE`, `CAMAT`, `LINEUP`'s row):
/// the map streams round them too (`map_stream::Lookouts`), not only round the car.
fn lookouts(mut commands: Commands) {
    let numbers = |var: &str| -> Vec<Vec<f32>> {
        std::env::var(var).map_or(Vec::new(), |spec| {
            (spec.split(';'))
                .map(|one| one.split(',').map(|s| s.trim().parse().unwrap()).collect())
                .collect()
        })
    };
    let mut at: Vec<Vec2> = Vec::new();
    for v in numbers("PLACE") {
        at.push(Vec2::new(v[0], v[1]));
    }
    for v in numbers("EYE") {
        at.extend([Vec2::new(v[0], v[1]), Vec2::new(v[3], v[4])]);
    }
    for v in numbers("CAMAT") {
        at.push(Vec2::new(v[0], v[1]));
    }
    // DRIVE's first point, until the car is there (`drive`).
    if let Some(v) = numbers("DRIVE").get(1) {
        at.push(Vec2::new(v[0], v[1]));
    }
    if let Some(row) = lineup_row() {
        at.push(row.0 + row.1 * row.2 / 2.0);
        commands.insert_resource(row);
    }
    commands.insert_resource(crate::net::map_stream::Lookouts(at));
}

/// CENSUS="frame[;frame…]": logs how many entities of each kind there are at those
/// frames (`net::client::census`), to tell what leaving left behind.
fn census(world: &mut World, mut frame: Local<u32>) {
    let Ok(spec) = std::env::var("CENSUS") else {
        return;
    };
    *frame += 1;
    if spec.split(';').any(|f| f.parse() == Ok(*frame)) {
        for (kind, count) in crate::net::client::census(world) {
            warn!("CENSUS {} {count} {kind}", *frame);
        }
    }
}

/// The later steps of `STEP`, from their frames on.
fn steps(mut frame: Local<u32>, mut strategy: ResMut<bevy::time::TimeUpdateStrategy>) {
    *frame += 1;
    let Ok(spec) = std::env::var("STEP") else {
        return;
    };
    for one in spec.split(',').skip(1) {
        let (step, at) = one.split_once('@').unwrap();
        if at.parse::<u32>().unwrap() == *frame {
            *strategy = bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f64(step.parse().unwrap()),
            );
        }
    }
}

fn shot(
    mut commands: Commands,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    *frame += 1;
    let at: u32 = std::env::var("FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    if let Ok(k) = std::env::var("KEYS") {
        // Released after the shot, so they're held in the frame it shows (or held over
        // `KEYSHELD="from,to"` frames instead).
        let held: Option<Vec<u32>> = std::env::var("KEYSHELD")
            .ok()
            .map(|s| s.split(',').map(|f| f.parse().unwrap()).collect());
        let (start, end) = held.map_or((at / 3, at + 1), |h| (h[0], h[1]));
        if *frame == start {
            for c in k.chars() {
                keys.press(key(c));
            }
        }
        if *frame == end {
            for c in k.chars() {
                keys.release(key(c));
            }
        }
    }
    if *frame == at {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(std::env::var("SHOT").unwrap()));
    }
    // ALSO="frame[;frame…]": shots at those frames too, beside the shot's file
    // (`out.png` -> `out-<frame>.png`).
    let also = std::env::var("ALSO").unwrap_or_default();
    if also.split(';').any(|f| f.parse() == Ok(*frame)) {
        let path = std::env::var("SHOT").unwrap();
        let path = std::path::Path::new(&path);
        let stem = path.file_stem().unwrap().to_string_lossy();
        let named = path.with_file_name(format!("{stem}-{}.png", *frame));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(named));
    }
    if *frame == at + 20 {
        exit.write(AppExit::Success);
    }
}

/// CLICK="x,y,frame[;x,y,frame…]": move the mouse to (x, y) in the window and click there
/// at that frame (as window events, which is what bevy_egui reads). The editor's hook reads
/// UICLICK instead (CLICK is its 3D clicks). `x,y,frame,x2,y2` drags to (x2, y2) over
/// 10 frames; a sixth value `r` or `m` uses the right or middle button.
fn click<const UI: bool>(
    mut frame: Local<u32>,
    windows: Query<Entity, With<Window>>,
    mut events: MessageWriter<bevy::window::WindowEvent>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var(if UI { "UICLICK" } else { "CLICK" }) else {
        return;
    };
    let window = windows.single().unwrap();
    for one in spec.split(';') {
        let words: Vec<&str> = one.split(',').collect();
        let v: Vec<f32> = (words.iter().take(5)).map(|s| s.parse().unwrap()).collect();
        let at = v[2] as u32;
        let from = Vec2::new(v[0], v[1]);
        let (to, end) = if v.len() >= 5 {
            (Vec2::new(v[3], v[4]), at + 12)
        } else {
            (from, at + 3)
        };
        let button = match words.get(5).copied() {
            Some("r") => MouseButton::Right,
            Some("m") => MouseButton::Middle,
            _ => MouseButton::Left,
        };
        if (at..end + 3).contains(&*frame) {
            let t = ((*frame as f32 - at as f32 - 2.0) / (end - at - 2) as f32).clamp(0.0, 1.0);
            events.write(
                CursorMoved {
                    window,
                    position: from.lerp(to, t),
                    delta: None,
                }
                .into(),
            );
        }
        let state = if *frame == at + 2 {
            bevy::input::ButtonState::Pressed
        } else if *frame == end {
            bevy::input::ButtonState::Released
        } else {
            continue;
        };
        events.write(
            bevy::input::mouse::MouseButtonInput {
                button,
                state,
                window,
            }
            .into(),
        );
    }
}

/// `BINDLOG=every`: every that many frames a warning line "BINDLOG …": whether the map
/// is open, its middle and scale, the car's speed and what the bindings ask for (the
/// throttle, the chase camera's and the map's zoom, the map's moves), and whether the
/// central menu is open.
fn bind_log(
    mut frame: Local<u32>,
    map: Option<Res<crate::map::MapView>>,
    wheel: Option<Res<crate::input::WheelInput>>,
    menu: Option<Res<crate::menu::central::CentralMenu>>,
    cars: Query<&crate::car::Car>,
) {
    *frame += 1;
    let Some(every) = std::env::var("BINDLOG")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
    else {
        return;
    };
    if !(*frame).is_multiple_of(every.max(1)) {
        return;
    }
    let (open, (center, scale)) =
        map.map_or((false, (Vec2::ZERO, 0.0)), |m| (m.open, m.center_scale()));
    let speed = cars.single().map_or(0.0, |car| car.body.velocity.length());
    let (throttle, zoom, map_zoom, moved) = wheel.map_or((None, false, false, Vec2::ZERO), |w| {
        (w.throttle, w.zoom_in, w.map_zoom_in, w.map_move)
    });
    let menu = menu.is_some_and(|m| m.is_open());
    warn!(
        "BINDLOG frame {} map {open} center {center:.0} scale {scale:.2} speed {speed:.1} throttle {throttle:?} zoom {zoom} map_zoom {map_zoom} map_move {moved} menu {menu}",
        *frame
    );
}

fn key(c: char) -> KeyCode {
    match c {
        'w' => KeyCode::KeyW,
        'e' => KeyCode::KeyE,
        'i' => KeyCode::KeyI,
        'a' => KeyCode::KeyA,
        'd' => KeyCode::KeyD,
        's' => KeyCode::KeyS,
        'f' => KeyCode::Digit1,
        'c' => KeyCode::KeyC,
        'm' => KeyCode::KeyM,
        'b' => KeyCode::KeyB,
        'r' => KeyCode::KeyR,
        '2' => KeyCode::Digit2,
        '3' => KeyCode::Digit3,
        '4' => KeyCode::Digit4,
        '5' => KeyCode::Digit5,
        '6' => KeyCode::Digit6,
        'E' => KeyCode::Enter,
        '+' => KeyCode::BracketRight,
        '-' => KeyCode::Slash,
        _ => KeyCode::Space,
    }
}

/// CAR="chassis[,engine]": start in that car of the catalogue (its place in it, and the
/// factory's engine option for it), bought from the server's showroom. CARAT=frame buys
/// it at that frame, not at once (the car given first then goes into the garage).
fn pick_car(
    connection: Option<ResMut<crate::net::Connection>>,
    cars: Query<&crate::car::Car>,
    mut done: Local<bool>,
    mut frame: Local<u32>,
) {
    let Ok(spec) = std::env::var("CAR") else {
        return;
    };
    *frame += 1;
    let at: u32 = std::env::var("CARAT").map_or(0, |at| at.parse().unwrap());
    if *frame < at {
        return;
    }
    let (Some(mut connection), Ok(car)) = (connection, cars.single()) else {
        return;
    };
    if std::mem::replace(&mut *done, true) {
        return;
    }
    let v: Vec<usize> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    // The trim of that chassis and factory engine.
    let catalogue = &car.setup.build.catalogue;
    let trim = crate::items::trim_of(catalogue, v[0], *v.get(1).unwrap_or(&0))
        .and_then(|trim| catalogue.trims.iter().position(|t| t.id == trim.id))
        .expect("a trim");
    connection.say(&crate::net::protocol::ToServer::Buy {
        trim: trim as u16,
        trade_in: false,
    });
}

/// A car of `line_up`'s row: drawn, not driven.
#[derive(Component)]
struct LinedUp;

/// Where `line_up` parks its row: the first car's end, along the road, the row's
/// length (m).
#[derive(Resource, Clone, Copy)]
struct LineupRow(Vec2, Vec2, f32);

/// LINEUP's row: the flattest straight of paved road in open land there is, looked for on
/// the whole map (the file in the repo: the game's own is streamed, and only near here).
fn lineup_row() -> Option<LineupRow> {
    use crate::terrain::format::class::{FOREST, WATER};
    let spec = std::env::var("LINEUP").ok()?;
    let v: Vec<usize> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let file = crate::terrain::Terrain::file().expect("LINEUP: the map's file in the repo");
    let terrain = crate::terrain::Terrain::read(&file).expect("LINEUP: the map");
    let length = 6.0 * v[1] as f32 + 6.0;
    let height = |p: Vec2| terrain.sample(p.x, p.y).0;
    let mut best = (f32::MAX, Vec2::ZERO, Vec2::X);
    for road in terrain
        .roads
        .iter()
        .filter(|r| r.for_cars() && r.kind.paved() && r.width >= 5.0)
    {
        for (i, &a) in road.points.iter().enumerate() {
            // The stretch from this point that's long enough, if it's straight.
            let Some(reach) = road.points[i..]
                .iter()
                .position(|b| a.distance(*b) >= length)
            else {
                continue;
            };
            let b = road.points[i + reach];
            let chord = (b - a).normalize();
            let bent =
                (road.points[i..i + reach].iter()).any(|p| (*p - a).perp_dot(chord).abs() > 0.3);
            if bent || !terrain.inside(a.x, a.y) || !terrain.inside(b.x, b.y) {
                continue;
            }
            let along = (b - a).normalize();
            let side = along.perp();
            // Level along and across, no forest or water there or to either side, and no
            // buildings near.
            let mut score = (height(b) - height(a)).abs() / a.distance(b) * 40.0;
            let mut blocked = false;
            for k in 0..4 {
                let p = a + along * (length * k as f32 / 3.0);
                for d in [-30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0] {
                    score = score.max((height(p + side * d) - height(p)).abs());
                    let q = p + side * d;
                    blocked |= matches!(terrain.land_class(q.x, q.y), FOREST | WATER);
                }
            }
            let middle = a + along * length / 2.0;
            let near = terrain
                .buildings
                .iter()
                .any(|building| building.outline.iter().any(|q| q.distance(middle) < 80.0));
            if near || blocked {
                continue;
            }
            if score < best.0 {
                best = (score, a, along);
            }
        }
    }
    let (score, start, along) = best;
    assert!(
        score < f32::MAX,
        "LINEUP: no open straight for {} cars",
        v[1]
    );
    Some(LineupRow(start, along, length))
}

/// LINEUP="first,count": `count` stock cars of the server's catalogue (each chassis with
/// each factory engine) from the `first`, parked one behind the other (6 m apart) on the
/// flattest straight of paved road in open land there is (`lineup_row`), so they can be
/// looked at from the side, once the map there is here. They're only drawn (`Looks`, as a
/// showroom's cars), dressed as `dress_up` says; the driven car stays where the server put
/// it, and `CARCAM` looks at the row.
fn line_up(
    mut commands: Commands,
    terrain: Res<crate::terrain::Terrain>,
    catalogue: Option<Res<crate::catalogue::Current>>,
    row: Option<Res<LineupRow>>,
    mut done: Local<bool>,
) {
    let (Ok(spec), Some(catalogue), Some(row)) = (std::env::var("LINEUP"), catalogue, row) else {
        return;
    };
    let LineupRow(start, along, length) = *row;
    if *done || !terrain.ground_settled(start + along * length / 2.0, length) {
        return;
    }
    *done = true;
    let v: Vec<usize> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let height = |p: Vec2| terrain.sample(p.x, p.y).0;
    // The catalogue's trims, each chassis with each of its factory engines.
    let stock: Vec<(usize, usize)> = (catalogue.chassis.iter().enumerate())
        .flat_map(|(c, chassis)| (0..chassis.engines.len()).map(move |o| (c, o)))
        .collect();
    for i in 0..v[1] {
        // The first car in front; cars face along -z of their heading, standing on the
        // road as it slopes along them.
        let p = start + along * (length - 6.0 - 6.0 * i as f32);
        let yaw = (-along.x).atan2(-along.y);
        let pitch = ((height(p + along * 1.3) - height(p - along * 1.3)) / 2.6).atan();
        let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
        let (chassis, option) = stock[(v[0] + i) % stock.len()];
        let trim = crate::items::trim_of(&catalogue, chassis, option).expect("a stock car");
        let mut tree = trim.car.clone();
        dress_up(&catalogue, &mut tree);
        let setup = crate::car::CarSetup::looked_at(&catalogue, &tree, &[]).expect("a car");
        let looks = crate::looks::Looks::of(&setup);
        let motion = crate::scene::at_rest(&looks);
        // (`Looks` are drawn from the centre of mass; the body's frame is on the ground.)
        let at = Vec3::new(p.x, height(p), p.y) - turn * looks.body_offset;
        let place = Transform::from_translation(at).with_rotation(turn);
        commands.spawn((LinedUp, place, motion, looks));
    }
}

/// TRIM="chassis,option": the driven car is that stock car of the server's catalogue
/// (`TRIM=0,1` the first chassis' second engine), dressed as below. UNFIT="Bonnet,Door":
/// without those body parts; FIT="FrontLip,SideSkirt" with those (in paint FITPAINT, a
/// place in the catalogue's paints, else the car's); FITIDS by the parts' ids (see
/// `dress_up`). Once the server gave a car, the wanted one is put in its place
/// (`ToServer::PutSpec`, which only a server trusting placements takes: `shot.sh`'s), so
/// it may be one no shop would build.
fn dress(
    connection: Option<ResMut<crate::net::Connection>>,
    cars: Query<&crate::car::Car>,
    mut done: Local<bool>,
) {
    let wanted = ["TRIM", "UNFIT", "FIT", "FITIDS", "UNSLOT", "BARE"]
        .iter()
        .any(|name| std::env::var(name).is_ok());
    let (true, false, Some(mut connection), Ok(car)) = (wanted, *done, connection, cars.single())
    else {
        return;
    };
    *done = true;
    let catalogue = car.setup.build.catalogue.clone();
    let mut tree = match std::env::var("TRIM") {
        Ok(trim) => {
            let (chassis, option) = trim.split_once(',').expect("TRIM: chassis,option");
            let (chassis, option) = (chassis.parse().unwrap(), option.parse().unwrap());
            let trim = crate::items::trim_of(&catalogue, chassis, option).expect("TRIM: a trim");
            trim.car.clone()
        }
        Err(_) => car.setup.car.clone(),
    };
    dress_up(&catalogue, &mut tree);
    let (build, parts) = tree.resolve(&catalogue).expect("a car");
    // The tune: a factory one on the engine's maps if they're at hand (the game never
    // bakes), else the car's as far as it goes, as a shop leaves it.
    use crate::physics::engine::{EngineBuild, ecu::Ecu};
    let (def, hardware) = (parts.ecu_def(), parts.hardware());
    let before = &car.setup.engine.build.ecu;
    let ecu = match (crate::workshop::at_hand(&hardware), &def.tune) {
        (Some(maps), _) => EngineBuild::on_maps(&parts, maps).ecu,
        (None, Some(tune)) if def.model.flashed => tune.clone(),
        (None, _) if before.cylinders == hardware.cylinders => Ecu {
            model: def.model,
            ..before.clone()
        },
        (None, _) => Ecu::blank(&hardware, def.model),
    };
    let spec = Box::new(crate::spec::CarSpec {
        car: tree,
        build,
        parts,
        ecu,
        cargo: Vec::new(),
    });
    connection.say(&crate::net::protocol::ToServer::PutSpec { spec });
}

/// Dresses a car's tree `car` as UNFIT, FIT, FITPAINT, FITIDS and WING say (see `dress`),
/// then empties the slots UNSLOT names anywhere in the tree (`;` apart, as the shop's
/// window names them: UNSLOT="Wheel, front left;Engine") and takes the tires off the
/// wheels BARE names (BARE="Wheel, rear left").
fn dress_up(catalogue: &crate::catalogue::Shared, car: &mut crate::items::Item) {
    dress_body(catalogue, car);
    use crate::items::Item;
    let list = |name: &str| std::env::var(name).unwrap_or_default();
    let (unslot, bare) = (list("UNSLOT"), list("BARE"));
    let named = |list: &str, name: &str| list.split(';').any(|s| s == name);
    // (By their paths: a wheel's slot is called with its corner, `items::slot_name`.)
    let was = car.clone();
    fn empty(item: &mut Item, path: &[u8], wanted: &dyn Fn(&[u8]) -> bool) {
        for (n, place) in item.slots.iter_mut().enumerate() {
            let path = [path, &[n as u8]].concat();
            if wanted(&path) {
                *place = None;
            } else if let Some(child) = place {
                empty(child, &path, wanted);
            }
        }
    }
    let wanted = |path: &[u8]| {
        crate::items::slot_name(catalogue, &was, path).is_some_and(|name| {
            named(&unslot, &name) || named(&bare.replace("Wheel", "Tire"), &name)
        })
    };
    empty(car, &[], &wanted);
}

/// Dresses a car's tree `car` as UNFIT, FIT, FITPAINT, FITIDS and WING say.
fn dress_body(catalogue: &crate::catalogue::Shared, car: &mut crate::items::Item) {
    use crate::items::{Item, Kind, Panel};
    let list = |name: &str| std::env::var(name).unwrap_or_default();
    let (strip, fit) = (list("UNFIT"), list("FIT"));
    let stock = car.resolve(catalogue).map_or(0, |(build, _)| build.paint);
    let paint = std::env::var("FITPAINT").map_or(stock, |p| p.parse().unwrap());
    let slots = car.def(catalogue).slots.clone();
    for (slot, item) in slots.iter().zip(&mut car.slots) {
        let Kind::Body(panel) = slot.kind else {
            continue;
        };
        let name = format!("{panel:?}");
        if strip.split(',').any(|s| s == name) {
            *item = None;
        }
        if fit.split(',').any(|s| s == name) {
            let def = (catalogue.defs.iter())
                .position(|d| d.kind == slot.kind)
                .unwrap();
            *item = Some(Item::new(catalogue, def, paint));
        }
    }
    // FITIDS="shrike.wing,t.manifold.turbo": parts by id, each into the first slot of its
    // kind in the tree, taking over what was on the part it replaces (WING="angle" sets a
    // wing's); a turbo onto every mount of the first manifold with mounts (so the manifold
    // goes first: FITIDS="t.manifold.turbo,turbocharger.45-mm"); "harlow.knuckle.front-modified"
    // into both front corners; a fender into both sides ("shrike.fender.wide").
    fn put(catalogue: &crate::catalogue::Catalogue, item: &mut Item, part: &Item) -> bool {
        let kind = part.def(catalogue).kind;
        let slots = item.def(catalogue).slots.clone();
        // Turbos on every mount, knuckles at both front corners, fenders on both sides.
        let takes = |slot: &crate::items::SlotDef| slot.takes(part.def(catalogue));
        if matches!(
            kind,
            Kind::Turbo | Kind::Knuckle | Kind::Body(Panel::Fender | Panel::Flare)
        ) && slots.iter().any(takes)
        {
            for (slot, place) in slots.iter().zip(&mut item.slots) {
                if takes(slot) {
                    let mut part = part.clone();
                    // (A knuckle takes over the hub, with the wheel on it.)
                    if let (Kind::Knuckle, Some(old)) = (kind, place.take()) {
                        part.slots = old.slots;
                    }
                    *place = Some(part);
                }
            }
            return true;
        }
        if let Some(place) = slots.iter().position(|slot| slot.kind == kind) {
            // What was on the part it replaces moves over where the new one takes it (a
            // blower manifold keeps the throttle body and injectors).
            let mut new = part.clone();
            let left = item.slots[place]
                .take()
                .map(|old| old.slots)
                .unwrap_or_default();
            let new_slots = new.def(catalogue).slots.clone();
            for child in left.into_iter().flatten() {
                let free = (new_slots.iter().zip(&mut new.slots))
                    .find(|(slot, place)| place.is_none() && slot.takes(child.def(catalogue)));
                if let Some((_, place)) = free {
                    *place = Some(child);
                }
            }
            item.slots[place] = Some(new);
            return true;
        }
        let children = item.slots.iter_mut().flatten();
        if kind == Kind::Body(Panel::Flare) {
            // (One on each fender.)
            return children.fold(false, |put_on, child| put(catalogue, child, part) | put_on);
        }
        let mut children = children;
        children.any(|child| put(catalogue, child, part))
    }
    let ids = list("FITIDS");
    for id in ids.split(',').filter(|id| !id.is_empty()) {
        // An engine whole by its assembly's id ("engine.b16r"; one of another
        // family after its mounts, where the server's catalogue has any).
        let assembly = (catalogue.assemblies.iter()).find(|assembly| assembly.id == id);
        let mut part = match assembly {
            Some(assembly) => assembly.item.clone(),
            None => {
                let def =
                    crate::items::by_id(catalogue, id).unwrap_or_else(|| panic!("no part {id}"));
                Item::new(catalogue, def, paint)
            }
        };
        if let (Ok(angle), Some(knob)) = (std::env::var("WING"), part.knobs.first_mut()) {
            *knob = angle.parse().unwrap();
        }
        assert!(put(catalogue, car, &part), "no slot for {id}");
    }
}

/// CARCAM="side,height,along[,ahead]": look at the driven car (with LINEUP at the middle
/// of the row; or `ahead` m ahead of it, e.g. 1.2 at the engine bay) from `side` m to
/// its right (negative: left), `height` m up and `along` m ahead of it.
#[allow(clippy::type_complexity)]
fn car_cam(
    mut cams: Query<&mut Transform, crate::mirrors::MainView>,
    car: Query<&Transform, (With<crate::car::Car>, Without<Camera3d>)>,
    row: Query<&Transform, (With<LinedUp>, Without<Camera3d>)>,
) {
    let Ok(spec) = std::env::var("CARCAM") else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let cars: Vec<&Transform> = match std::env::var("LINEUP") {
        Ok(_) => row.iter().collect(),
        Err(_) => car.iter().collect(),
    };
    let Some(first) = cars.first() else {
        return;
    };
    let middle = cars.iter().map(|t| t.translation).sum::<Vec3>() / cars.len() as f32;
    let ahead = first.rotation * Vec3::new(0.0, 0.0, -v.get(3).copied().unwrap_or(0.0));
    let middle = middle + ahead;
    let eye = middle + first.rotation * Vec3::new(v[0], 0.0, -v[2]) + Vec3::Y * v[1];
    for mut t in &mut cams {
        *t = Transform::from_translation(eye).looking_at(middle + Vec3::Y * 0.3, Vec3::Y);
    }
}

/// `EYE` and `CAMAT`: the camera stands at a map point.
pub fn map_cam(
    terrain: Res<crate::terrain::Terrain>,
    mut cams: Query<&mut Transform, crate::mirrors::MainView>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    if let Ok(spec) = std::env::var("EYE") {
        // EYE="x,z,height,tx,tz": from (x, z), `height` m above the ground there, look at
        // (tx, tz) 1.5 m above the ground (a view down a street).
        // A sixth value `1`: the eye on the road nearest (x, z), in its right-hand lane; a
        // seventh: how high above the ground the target is (m, for tall things).
        // Several, `;` apart, each in turn: EYETURNS="from,frames" is the frame the second
        // takes over and how many frames each has from there.
        let eyes: Vec<&str> = spec.split(';').collect();
        let turn = std::env::var("EYETURNS").map_or(0, |turns| {
            let (from, each) = turns.split_once(',').unwrap();
            let (from, each): (u32, u32) = (from.parse().unwrap(), each.parse().unwrap());
            (*frame + each).saturating_sub(from) / each
        });
        let spec = eyes[(turn as usize).min(eyes.len() - 1)];
        let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
        let mut from = Vec2::new(v[0], v[1]);
        let up = v.get(6).copied().unwrap_or(1.5);
        let target = Vec3::new(v[3], terrain.sample(v[3], v[4]).0 + up, v[4]);
        if v.get(5) == Some(&1.0)
            && let Some((spot, _)) = terrain.drive_spot(from, target.xz() - from)
        {
            from = spot;
        }
        let eye = Vec3::new(from.x, terrain.sample(from.x, from.y).0 + v[2], from.y);
        for mut t in &mut cams {
            *t = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        }
        return;
    }
    if let Ok(spec) = std::env::var("CAMAT") {
        // CAMAT="x,z,back,height": look at (x, z) from `back` m south and `height` m up.
        let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
        let ty = terrain.sample(v[0], v[1]).0;
        let eye = Vec3::new(v[0], ty + v[3], v[1] + v[2]);
        for mut t in &mut cams {
            *t = Transform::from_translation(eye).looking_at(Vec3::new(v[0], ty, v[1]), Vec3::Y);
        }
    }
}

/// WHEELLOG=1: print the wheel input and drivetrain state twice a second, and pretend the
/// window has focus (Xvfb never gives it, and force feedback fades out without it).
pub struct WheelLogPlugin;
impl Plugin for WheelLogPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("WHEELLOG").is_ok() {
            app.add_systems(Update, wheel_log).add_systems(
                PreUpdate,
                |mut windows: Query<&mut Window>| {
                    for mut w in &mut windows {
                        w.focused = true;
                    }
                },
            );
        }
    }
}
fn wheel_log(
    time: Res<Time<Real>>,
    wheel: Res<crate::input::WheelInput>,
    cars: Query<&crate::car::Car>,
    ffb: Res<crate::wheel_base::ForceFeedback>,
    mut last: Local<f32>,
) {
    let t = time.elapsed_secs();
    // (No car while joining.)
    let Ok(car) = cars.single() else {
        return;
    };
    if t - *last < 0.5 {
        return;
    }
    *last = t;
    eprintln!(
        "WHEEL t {t:6.1} steer {:?} thr {:?} clutch {:?} shifter {:?} | gear {} rpm {:5.0} running {} speed {:5.2} | torque {:7.1} ffb {:.3} {:?}",
        wheel.steer,
        wheel.throttle,
        wheel.clutch,
        wheel.shifter,
        car.drivetrain.gear,
        car.drivetrain.rpm,
        car.drivetrain.running,
        car.forward_speed(),
        car.rack.total(),
        ffb.level,
        ffb.problem
    );
}

/// PROXYCAM="distance,height,bearing[,1]": look at the other player's car (the first
/// named remote car) from `distance` m away towards `bearing` (degrees from north,
/// clockwise), `height` m up; with a fourth value `1` the eye stays where it was first put,
/// still looking at the car (watching it drive or fly away). Once it's been seen, the view
/// stays as it was last while the car isn't there (out of range, `ToClient::Gone`): else
/// the game's own camera would show in between.
#[allow(clippy::type_complexity)]
fn proxy_cam(
    mut fixed: Local<Option<Vec3>>,
    mut last: Local<Option<Transform>>,
    mut cams: Query<&mut Transform, crate::mirrors::MainView>,
    // The named remote cars: the other players'.
    proxies: Query<
        &Transform,
        (
            With<crate::net::client::RemoteCar>,
            With<crate::net::client::Tag>,
            Without<Camera3d>,
        ),
    >,
) {
    let Ok(spec) = std::env::var("PROXYCAM") else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let view = match proxies.iter().next() {
        Some(car) => {
            let target = car.translation;
            let bearing = v[2].to_radians();
            let mut eye = target + Vec3::new(bearing.sin() * v[0], v[1], -bearing.cos() * v[0]);
            if v.get(3) == Some(&1.0) {
                eye = *fixed.get_or_insert(eye);
            }
            *last.insert(Transform::from_translation(eye).looking_at(target, Vec3::Y))
        }
        None => match *last {
            Some(view) => view,
            None => return,
        },
    };
    for mut t in &mut cams {
        *t = view;
    }
}

/// TRAFFICCAM="back,height[,nth]": follow the nth (default 0) nearest traffic car (sent by
/// the server) to the
/// player from `back` m behind it and `height` m up (and a fourth number: that far to
/// its right, looking at it). With BRAKING=1 only cars braking (their brake lamps lit),
/// with SIGNALLING=1 only cars with an indicator on (turning, or a wreck's hazards), with
/// HAZARDS=1 only those with both on (with BREAKDOWNS=1 a car breaks down on the
/// motorway's shoulder near the player as soon as it may: `traffic::breakdown`), with
/// LORRY=1 only lorries, with TRACTOR=1 only tractors (TRACTOR=field: field ones, with
/// the cultivator) (`looks::Rig`s of those models;
/// with TRACTORS=1 every car on a country road that may be a tractor is one, and a field
/// tractor works near the player as soon as it may: `traffic::spawn`).
#[allow(clippy::type_complexity)]
fn traffic_cam(
    mut cams: Query<&mut Transform, crate::mirrors::MainView>,
    cars: Query<&crate::car::Car>,
    traffic: Query<
        (
            &Transform,
            &crate::looks::Motion,
            Option<&crate::looks::Rig>,
        ),
        (
            With<crate::net::client::RemoteCar>,
            Without<crate::net::client::Tag>,
            Without<Camera3d>,
        ),
    >,
) {
    let Ok(spec) = std::env::var("TRAFFICCAM") else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let Some(player) = cars.iter().next() else {
        return;
    };
    let braking = std::env::var("BRAKING").is_ok();
    let signalling = std::env::var("SIGNALLING").is_ok();
    let hazards = std::env::var("HAZARDS").is_ok();
    let model = |names: &[&str]| -> Vec<u64> {
        (names.iter())
            .map(|name| crate::catalogue::models::fingerprint(name))
            .collect()
    };
    let wanted = if std::env::var("LORRY").is_ok() {
        Some(model(&["lorry"]))
    } else if let Ok(which) = std::env::var("TRACTOR") {
        Some(match which.as_str() {
            "field" => model(&["tractor_cultivator"]),
            _ => model(&["tractor", "tractor_cultivator"]),
        })
    } else {
        None
    };
    let mut near: Vec<&Transform> = (traffic.iter())
        .filter(|(_, motion, _)| !braking || motion.lamps.braking)
        .filter(|(_, motion, _)| !signalling || motion.lamps.indicators.contains(&true))
        .filter(|(_, motion, _)| !hazards || motion.lamps.indicators == [true; 2])
        .filter(|(.., rig)| {
            (wanted.as_ref()).is_none_or(|models| rig.is_some_and(|r| models.contains(&r.model)))
        })
        .map(|(t, ..)| t)
        .collect();
    near.sort_by(|a, b| {
        a.translation
            .distance(player.body.position)
            .total_cmp(&b.translation.distance(player.body.position))
    });
    let Some(body) = near.get(v.get(2).copied().unwrap_or(0.0) as usize) else {
        return;
    };
    let forward = body.rotation * Vec3::NEG_Z;
    // A fourth number: that far to its right (negative: left), looking at it.
    let side = v.get(3).copied().unwrap_or(0.0);
    let eye = body.translation - forward * v[0] + Vec3::Y * v[1] + body.rotation * Vec3::X * side;
    let at = if side == 0.0 {
        body.translation + forward * 6.0
    } else {
        body.translation
    };
    for mut t in &mut cams {
        *t = Transform::from_translation(eye).looking_at(at, Vec3::Y);
    }
}

/// TRAINCAM="side,height,ahead": look at the first line's train from that far to its
/// right (negative: left), up and ahead of its middle (along the line's way).
fn train_cam(
    mut cams: Query<&mut Transform, crate::mirrors::MainView>,
    trains: Query<&Transform, (With<crate::rail::show::Shown>, Without<Camera3d>)>,
) {
    let Ok(spec) = std::env::var("TRAINCAM") else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let Some(train) = trains.iter().next() else {
        return;
    };
    let eye = train.translation + train.rotation * Vec3::new(v[0], 0.0, -v[2]) + Vec3::Y * v[1];
    for mut t in &mut cams {
        *t =
            Transform::from_translation(eye).looking_at(train.translation + Vec3::Y * 2.0, Vec3::Y);
    }
}

/// PLACE="x,z,frame[,heading[,speed]]": put the car being driven on the road nearest map
/// point (x, z) at that frame (with PLACE_EXACT=1 exactly there, e.g. on an event's marker
/// in a parking lot, facing `heading`: degrees, 0 north (−z), 90 west, as
/// `car::heading`), moving ahead at `speed` (m/s, wheels rolling with it); several are
/// `;` apart (e.g. a race's grid, then its first checkpoint).
fn place_car(
    terrain: Res<crate::terrain::Terrain>,
    mut cars: Query<&mut crate::car::Car>,
    (mut frame, mut done): (Local<u32>, Local<usize>),
    connection: Option<ResMut<crate::net::Connection>>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var("PLACE") else {
        return;
    };
    // The next one due, once the car is there and the map round the place is here (from
    // its frame on: it waits for them, the frames counting on).
    let Some(v) = spec.split(';').nth(*done).map(|one| {
        let v: Vec<f32> = one.split(',').map(|s| s.trim().parse().unwrap()).collect();
        v
    }) else {
        return;
    };
    let target = Vec2::new(v[0], v[1]);
    if *frame < v[2] as u32 || !terrain.settled(target, crate::net::map_stream::HOLD) {
        return;
    }
    let Ok(mut car) = cars.single_mut() else {
        return;
    };
    if *frame > v[2] as u32 {
        warn!("Shot: PLACE {target} at frame {} (for {})", *frame, v[2]);
    }
    *done += 1;
    let heading = (car.body.rotation * Vec3::NEG_Z).xz();
    if std::env::var("PLACE_EXACT").is_ok() {
        let yaw = (v.get(3).map(|d| d.to_radians()))
            .unwrap_or_else(|| crate::car::heading(car.body.rotation));
        car.place(&terrain, target, yaw);
    } else if let Some((spot, yaw)) = terrain.drive_spot(target, heading) {
        car.place(&terrain, spot, yaw);
    }
    if let Some(&speed) = v.get(4) {
        car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
        car.parking_brake = false;
        let radii = [true, false].map(|front| car.setup.axle(front).tire.radius);
        for corner in &mut car.corners {
            corner.omega = speed / radii[usize::from(!corner.front)];
        }
    }
    tell_server(&car, connection);
}

/// DRIVE="speed,from;x,z;x,z…": from that frame on, the driven car goes along the roads
/// through those map points (the shortest way, as a race's route) at that speed (m/s),
/// in the right-hand half of the road: put there afresh every `DRIVE_EVERY` frames (as
/// `PLACE` with a speed), coasting between. It waits wherever the map round the next
/// spot isn't here yet (the car would wait too). For measuring a drive (with `STEP`,
/// `SLOWFRAMES`, a trace).
#[allow(clippy::type_complexity)]
fn drive(
    terrain: Res<crate::terrain::Terrain>,
    time: Res<Time>,
    mut cars: Query<&mut crate::car::Car>,
    (mut frame, mut route, mut along): (Local<u32>, Local<Option<Vec<(Vec2, f32)>>>, Local<f32>),
    connection: Option<ResMut<crate::net::Connection>>,
    lookouts: Option<ResMut<crate::net::map_stream::Lookouts>>,
) {
    const DRIVE_EVERY: u32 = 10;
    *frame += 1;
    let Ok(spec) = std::env::var("DRIVE") else {
        return;
    };
    let mut parts = spec.split(';');
    let head: Vec<f32> = (parts.next().unwrap().split(','))
        .map(|s| s.trim().parse().unwrap())
        .collect();
    let (speed, from) = (head[0], head[1] as u32);
    if *frame < from || terrain.roads.is_empty() {
        return;
    }
    let line = route.get_or_insert_with(|| {
        let via: Vec<Vec2> = parts
            .map(|p| {
                let (x, z) = p.split_once(',').unwrap();
                Vec2::new(x.trim().parse().unwrap(), z.trim().parse().unwrap())
            })
            // Each on the nearest road for cars.
            .map(|p: Vec2| {
                (terrain.roads.iter())
                    .filter(|road| road.for_cars())
                    .flat_map(|road| road.points.iter().copied())
                    .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
                    .unwrap_or(p)
            })
            .collect();
        let found = crate::events::routes::Roads::new(&terrain)
            .route(&via, false, &[])
            .unwrap_or_else(|why| panic!("DRIVE: no route through {via:?}: {why}"));
        let mut length = 0.0;
        let mut line = vec![(found.line[0], 0.0)];
        for pair in found.line.windows(2) {
            length += pair[0].distance(pair[1]);
            line.push((pair[1], length));
        }
        let widths = found.widths;
        let shifted = (0..line.len())
            .map(|i| {
                let (a, b) = (
                    line[i.saturating_sub(1)].0,
                    line[(i + 1).min(line.len() - 1)].0,
                );
                let ahead = (b - a).normalize_or_zero();
                let right = Vec2::new(-ahead.y, ahead.x);
                (line[i].0 + right * widths[i] / 4.0, line[i].1)
            })
            .collect::<Vec<_>>();
        warn!("DRIVE: {length:.0} m from frame {}", *frame);
        shifted
    });
    let Some(&(_, total)) = line.last() else {
        return;
    };
    if *along >= total {
        return;
    }
    let at = |s: f32| {
        let i = line
            .partition_point(|&(_, d)| d <= s)
            .clamp(1, line.len() - 1);
        let ((a, da), (b, db)) = (line[i - 1], line[i]);
        (
            a.lerp(b, ((s - da) / (db - da).max(1e-3)).clamp(0.0, 1.0)),
            b - a,
        )
    };
    let (p, ahead) = at(*along);
    if !terrain.settled(p, crate::net::map_stream::HOLD) {
        return;
    }
    let first = *along == 0.0;
    *along += speed * time.delta_secs();
    if *along >= total {
        let stats = connection.as_ref().and_then(|c| c.stream_stats());
        warn!("DRIVE: done at frame {}; streaming {stats:?}", *frame);
    }
    if !first && (*frame - from) % DRIVE_EVERY != 0 {
        return;
    }
    let Ok(mut car) = cars.single_mut() else {
        return;
    };
    // The first point no longer a lookout (`lookouts`): the map comes round the car now.
    if first && let Some(mut lookouts) = lookouts {
        let start: Vec<f32> = (spec.split(';').nth(1).unwrap().split(','))
            .map(|s| s.trim().parse().unwrap())
            .collect();
        lookouts.0.retain(|at| *at != Vec2::new(start[0], start[1]));
    }
    car.place(&terrain, p, (-ahead.x).atan2(-ahead.y));
    car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
    car.parking_brake = false;
    let radii = [true, false].map(|front| car.setup.axle(front).tire.radius);
    for corner in &mut car.corners {
        corner.omega = speed / radii[usize::from(!corner.front)];
    }
    tell_server(&car, connection);
}

/// When the frame's main schedule began (`SLOWFRAMES`).
#[derive(Resource)]
struct FrameStart(std::time::Instant);

fn frame_start(mut commands: Commands) {
    commands.insert_resource(FrameStart(std::time::Instant::now()));
}

/// SLOWFRAMES="ms": logs every frame whose main schedule (`First` to `Last`, the CPU's
/// work outside rendering) took longer than that ("SLOW frame …"), and at the shot's
/// frame the longest.
fn slow_frames(start: Option<Res<FrameStart>>, mut frame: Local<u32>, mut most: Local<(f32, u32)>) {
    *frame += 1;
    let (Ok(limit), Some(start)) = (std::env::var("SLOWFRAMES"), start) else {
        return;
    };
    let ms = start.0.elapsed().as_secs_f32() * 1000.0;
    if ms > most.0 {
        *most = (ms, *frame);
    }
    if ms > limit.parse::<f32>().unwrap() {
        warn!("SLOW frame {}: {ms:.0} ms", *frame);
    }
    let at: u32 = std::env::var("FRAMES").map_or(120, |f| f.parse().unwrap());
    if *frame == at {
        warn!(
            "SLOWFRAMES: the longest {:.0} ms at frame {}",
            most.0, most.1
        );
    }
}

/// PARKED=1: the driven car stands on the spawn point in the middle of the road (its
/// left side sunlit by day), with no traffic unless `TRAFFIC` says otherwise: a car to
/// be looked at. Put there (as `PLACE` does) whenever the server gave another car (the
/// first, the one `dress` or `CAR` asked for).
fn park(
    terrain: Res<crate::terrain::Terrain>,
    mut cars: Query<(Entity, &mut crate::car::Car)>,
    connection: Option<ResMut<crate::net::Connection>>,
    mut parked: Local<Option<(Entity, crate::items::Item)>>,
) {
    if std::env::var("PARKED").is_err() {
        return;
    }
    let (Ok((entity, mut car)), Some(connection)) = (cars.single_mut(), connection) else {
        return;
    };
    let now = (entity, car.setup.car.clone());
    if parked.as_ref() == Some(&now) {
        return;
    }
    *parked = Some(now);
    let spawn = crate::terrain::Spawn::for_map(&terrain);
    let Some(&(p, yaw)) = terrain.road_spawns(&spawn, 1, 0.0).first() else {
        return;
    };
    car.place(&terrain, p, yaw);
    tell_server(&car, Some(connection));
}

/// The car as a shot changed it, put on the server's (`CAR_SIM_TRUST_PLACEMENTS`, which
/// `shot.sh` sets): the server's word goes otherwise.
fn tell_server(car: &crate::car::Car, connection: Option<ResMut<crate::net::Connection>>) {
    if let Some(mut connection) = connection {
        let state = crate::snapshot::save(car);
        connection.say(&crate::net::protocol::ToServer::Put { state });
    }
}

/// FUEL="litres[,ethanol]": the driven car has that much (with such a share of ethanol) in its tank from frame 160 on (after a
/// join and `PLACE`; for the gas station's pump).
fn drain(
    mut cars: Query<&mut crate::car::Car>,
    mut frame: Local<u32>,
    connection: Option<ResMut<crate::net::Connection>>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var("FUEL") else {
        return;
    };
    if *frame != 160 {
        return;
    }
    if let Ok(mut car) = cars.single_mut() {
        let (litres, ethanol) = spec.split_once(',').unwrap_or((&spec, "0"));
        let mix = crate::physics::fuel::Grade {
            octane: 95.0,
            ethanol: ethanol.parse().unwrap(),
        };
        car.fuel = crate::physics::fuel::Fuel::with(litres.parse().unwrap(), mix);
        car.load_fuel();
        tell_server(&car, connection);
    }
}

/// FLAT="front left;rear right": the driven car's tires at those corners (`items::CORNERS`'
/// names) pop at frame `FLATAT` (default 160, after a join and `PLACE`).
fn pop(
    mut cars: Query<&mut crate::car::Car>,
    mut frame: Local<u32>,
    connection: Option<ResMut<crate::net::Connection>>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var("FLAT") else {
        return;
    };
    let at = std::env::var("FLATAT").map_or(160, |at| at.parse().unwrap());
    if *frame != at {
        return;
    }
    if let Ok(mut car) = cars.single_mut() {
        for (corner, name) in crate::items::CORNERS.iter().enumerate() {
            if spec.split(';').any(|s| s.trim() == *name) {
                car.corners[corner].tread.cords = 1.0;
            }
        }
        tell_server(&car, connection);
    }
}

/// TOPPLE="side,frame": at that frame, moves the driven car that far to its right (negative:
/// left) and lays it on its roof (for the rescue helicopter, R).
fn topple(
    terrain: Res<crate::terrain::Terrain>,
    mut cars: Query<&mut crate::car::Car>,
    mut frame: Local<u32>,
    connection: Option<ResMut<crate::net::Connection>>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var("TOPPLE") else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    if *frame != v[1] as u32 {
        return;
    }
    let Ok(mut car) = cars.single_mut() else {
        return;
    };
    let yaw = crate::car::heading(car.body.rotation);
    let p = car.body.position.xz() + Vec2::new(yaw.cos(), -yaw.sin()) * v[0];
    car.place(&terrain, p, yaw);
    car.body.position.y += 1.0;
    car.body.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(3.0);
    tell_server(&car, connection);
}

/// HELICAM="side,height,along": like CARCAM for the driven car, looking at the middle
/// between it and the nearest helicopter (at the car while there's none).
#[allow(clippy::type_complexity)]
fn heli_cam(
    mut cams: Query<&mut Transform, crate::mirrors::MainView>,
    cars: Query<(&crate::car::Car, &Transform), Without<Camera3d>>,
    helis: Query<
        &Transform,
        (
            With<crate::heli::Heli>,
            Without<Camera3d>,
            Without<crate::car::Car>,
        ),
    >,
) {
    let Ok(spec) = std::env::var("HELICAM") else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let Some((_, car)) = cars.iter().next() else {
        return;
    };
    let yaw = crate::car::heading(car.rotation);
    let at = car.translation;
    let heli = (helis.iter().map(|t| t.translation))
        .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
    let middle = heli.map_or(at, |h| (h + at) / 2.0);
    let eye = at + Quat::from_rotation_y(yaw) * Vec3::new(v[0], 0.0, -v[2]) + Vec3::Y * v[1];
    for mut t in &mut cams {
        *t = Transform::from_translation(eye).looking_at(middle, Vec3::Y);
    }
}

/// The map editor's hook: screenshots and clicks, and `EDITCAM="x,z,height,yaw,pitch"`
/// (degrees; yaw 0 looks north, pitch negative looks down) placing the fly camera.
pub struct EditorShotPlugin;
impl Plugin for EditorShotPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("SHOT").is_ok() {
            // No window-event clicks (as `click` sends for egui): egui would take the
            // pointer and bevy_egui release the button.
            app.add_systems(PreUpdate, shot.after(bevy::input::InputSystems));
            app.add_systems(PreUpdate, edit_cam);
            app.add_systems(PreUpdate, click::<true>.before(bevy::input::InputSystems));
            app.add_systems(PreUpdate, edit_keys.after(bevy::input::InputSystems));
            app.add_systems(PreUpdate, edit_click.after(bevy::input::InputSystems));
            app.add_systems(PreUpdate, taps.before(bevy::input::InputSystems));
        }
    }
}

/// The catalogue viewer's hook: screenshots, clicks and taps (egui's), no map; and
/// `DRAG="across,down,notches,frame"`, the picture dragged with the left button and the wheel
/// turned over ten frames from that one (put the pointer over it first: `UICLICK`).
pub struct ViewerShotPlugin;
impl Plugin for ViewerShotPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("SHOT").is_ok() {
            app.add_systems(PreUpdate, shot.after(bevy::input::InputSystems));
            app.add_systems(PreUpdate, click::<true>.before(bevy::input::InputSystems));
            app.add_systems(PreUpdate, taps.before(bevy::input::InputSystems));
            app.add_systems(PreUpdate, drag.before(bevy::input::InputSystems));
        }
    }
}

/// `DRAG` (`ViewerShotPlugin`).
fn drag(
    mut frame: Local<u32>,
    windows: Query<Entity, With<Window>>,
    mut buttons: MessageWriter<bevy::input::mouse::MouseButtonInput>,
    mut motion: MessageWriter<bevy::input::mouse::MouseMotion>,
    mut wheel: MessageWriter<bevy::input::mouse::MouseWheel>,
) {
    use bevy::input::ButtonState::{Pressed, Released};
    *frame += 1;
    let (Ok(spec), Ok(window)) = (std::env::var("DRAG"), windows.single()) else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let at = v[3] as u32;
    let state = match *frame {
        now if now == at => Pressed,
        now if now == at + 11 => Released,
        _ => {
            if (at + 1..=at + 10).contains(&*frame) {
                let delta = Vec2::new(v[0], v[1]) / 10.0;
                motion.write(bevy::input::mouse::MouseMotion { delta });
                wheel.write(bevy::input::mouse::MouseWheel {
                    unit: bevy::input::mouse::MouseScrollUnit::Line,
                    x: 0.0,
                    y: v[2] / 10.0,
                    window,
                    phase: bevy::input::touch::TouchPhase::Moved,
                });
            }
            return;
        }
    };
    buttons.write(bevy::input::mouse::MouseButtonInput {
        button: MouseButton::Left,
        state,
        window,
    });
}

fn edit_cam(
    mut frame: Local<u32>,
    terrain: Res<crate::terrain::Terrain>,
    mut cams: Query<(&mut crate::editor::camera::FlyCamera, &mut Transform)>,
) {
    // Only at the start (the scenery loads around it), so the camera can move later.
    *frame += 1;
    let Ok(spec) = std::env::var("EDITCAM") else {
        return;
    };
    if *frame > 20 {
        return;
    }
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    for (mut cam, mut transform) in &mut cams {
        cam.yaw = v[3].to_radians();
        cam.pitch = v[4].to_radians();
        transform.translation = Vec3::new(v[0], terrain.sample(v[0], v[1]).0 + v[2], v[1]);
    }
}

/// The editor reads the window's cursor and the mouse buttons (not window events), so
/// CLICK sets those too; `CLICK="x,y,frame,x2,y2"` drags from (x, y) to (x2, y2).
fn edit_click(
    mut frame: Local<u32>,
    mut windows: Query<&mut Window>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var("CLICK") else {
        return;
    };
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    for one in spec.split(';') {
        let v: Vec<f32> = one.split(',').map(|s| s.parse().unwrap()).collect();
        let at = v[2] as u32;
        let drag = v.len() >= 5;
        let (from, to) = (
            Vec2::new(v[0], v[1]),
            if drag {
                Vec2::new(v[3], v[4])
            } else {
                Vec2::new(v[0], v[1])
            },
        );
        let end = if drag { at + 12 } else { at + 3 };
        if (at..=end + 3).contains(&*frame) {
            let t = ((*frame as f32 - at as f32 - 2.0) / (end - at - 2) as f32).clamp(0.0, 1.0);
            window.set_cursor_position(Some(from.lerp(to, t)));
        }
        // Held every frame (something releases an injected press otherwise).
        if (at + 2..end).contains(&*frame) {
            buttons.press(MouseButton::Left);
        }
        if *frame == end {
            buttons.release(MouseButton::Left);
        }
    }
}

/// `EDITKEYS="Digit2@25;Enter@60"`: taps those keys (by `KeyCode` name) at those frames;
/// `ControlLeft+KeyZ@50` holds the first while tapping the second.
fn edit_keys(mut frame: Local<u32>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    *frame += 1;
    let Ok(spec) = std::env::var("EDITKEYS") else {
        return;
    };
    let code = |name: &str| match name {
        "Digit1" => KeyCode::Digit1,
        "Digit2" => KeyCode::Digit2,
        "Digit3" => KeyCode::Digit3,
        "Digit4" => KeyCode::Digit4,
        "Digit5" => KeyCode::Digit5,
        "Digit6" => KeyCode::Digit6,
        "Digit7" => KeyCode::Digit7,
        "Enter" => KeyCode::Enter,
        "Escape" => KeyCode::Escape,
        "Delete" => KeyCode::Delete,
        "Backspace" => KeyCode::Backspace,
        "KeyB" => KeyCode::KeyB,
        "KeyC" => KeyCode::KeyC,
        "KeyG" => KeyCode::KeyG,
        "KeyX" => KeyCode::KeyX,
        "KeyZ" => KeyCode::KeyZ,
        "KeyY" => KeyCode::KeyY,
        "KeyS" => KeyCode::KeyS,
        "KeyM" => KeyCode::KeyM,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "ControlLeft" => KeyCode::ControlLeft,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "F5" => KeyCode::F5,
        other => panic!("EDITKEYS: unknown key {other}"),
    };
    for one in spec.split(';') {
        let (names, at) = one.split_once('@').unwrap();
        let at: u32 = at.parse().unwrap();
        let names: Vec<KeyCode> = names.split('+').map(code).collect();
        if *frame == at {
            names.iter().for_each(|k| keys.press(*k));
        }
        if *frame == at + 1 {
            names.iter().for_each(|k| keys.release(*k));
        }
    }
}

/// LOOK="yaw,pitch": turns the driver's head (degrees; yaw to the left, pitch up) in the
/// driver's view (keys `c`), every frame.
fn look(mut cams: Query<&mut crate::camera::ChaseCamera>) {
    let Ok(spec) = std::env::var("LOOK") else {
        return;
    };
    let v: Vec<f32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    for mut camera in &mut cams {
        camera.look(v[0].to_radians(), v[1].to_radians());
    }
}

/// PRESET="lowest|low|medium|high": the graphics preset (before `BUILDINGS`, `WATER`).
fn preset(graphics: Option<ResMut<crate::graphics::Graphics>>) {
    use crate::graphics::Preset;
    let (Ok(spec), Some(mut graphics)) = (std::env::var("PRESET"), graphics) else {
        return;
    };
    let preset = (Preset::ALL.into_iter())
        .find(|p| p.name().eq_ignore_ascii_case(&spec))
        .expect("PRESET: lowest, low, medium or high");
    let wanted = preset.applied(*graphics);
    if *graphics != wanted {
        *graphics = wanted;
    }
}

/// FRAMETIMES="from": logs the frames' average and longest time (real time) from that
/// frame to the shot's, for comparing settings (lavapipe draws on the CPU).
fn frame_times(time: Res<Time<Real>>, mut frame: Local<u32>, mut times: Local<Vec<f32>>) {
    let Ok(from) = std::env::var("FRAMETIMES") else {
        return;
    };
    let from: u32 = from.parse().unwrap();
    let at: u32 = std::env::var("FRAMES").map_or(120, |f| f.parse().unwrap());
    *frame += 1;
    if *frame > from && *frame <= at {
        times.push(time.delta_secs() * 1000.0);
    }
    if *frame == at && !times.is_empty() {
        let mean = times.iter().sum::<f32>() / times.len() as f32;
        let most = times.iter().copied().fold(0.0, f32::max);
        warn!(
            "FRAMETIMES {} frames: {mean:.1} ms on average, the longest {most:.1} ms",
            times.len()
        );
    }
}

/// SMOKE="from,to": the spray's particles, the quads drawn and the screens' worth of
/// pixels the puffs' quads cover (`spray::Figures`) over those frames, logged at `to` as
/// means a frame and the most in one ("SMOKE …").
#[allow(clippy::type_complexity)]
fn smoke(
    figures: Res<crate::spray::Figures>,
    mut frame: Local<u32>,
    mut sums: Local<(u32, f64, [f64; 3], f64, usize, f32, f64)>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var("SMOKE") else {
        return;
    };
    let v: Vec<u32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let (from, to) = (v[0], v[1]);
    if *frame < from || *frame > to {
        return;
    }
    let covered: f32 = figures.coverage.iter().sum();
    sums.0 += 1;
    sums.1 += figures.particles as f64;
    sums.6 += figures.quads as f64;
    for (s, c) in sums.2.iter_mut().zip(figures.coverage) {
        *s += c as f64;
    }
    sums.3 += figures.weighted as f64;
    sums.4 = sums.4.max(figures.particles);
    sums.5 = sums.5.max(covered);
    if *frame == to {
        let n = sums.0.max(1) as f64;
        let [near, mid, far] = sums.2.map(|s| s / n);
        warn!(
            "SMOKE frames {from}..{to}: particles {:.0} a frame (most {}), drawn {:.0}, screens covered {:.1} a frame (under {} m {near:.1}, under {} m {mid:.1}, beyond {far:.1}; most {:.1}), weighted by opacity {:.2}",
            sums.1 / n,
            sums.4,
            sums.6 / n,
            near + mid + far,
            crate::spray::Figures::NEAR,
            crate::spray::Figures::MID,
            sums.5,
            sums.3 / n,
        );
    }
}

/// BUILDINGS="simple|detailed": the houses' level of detail (the graphics setting).
fn buildings_detail(graphics: Option<ResMut<crate::graphics::Graphics>>) {
    let (Ok(spec), Some(mut graphics)) = (std::env::var("BUILDINGS"), graphics) else {
        return;
    };
    let wanted = match spec.as_str() {
        "simple" => crate::graphics::Buildings::Simple,
        _ => crate::graphics::Buildings::Detailed,
    };
    if graphics.buildings != wanted {
        graphics.buildings = wanted;
    }
}

/// GRAPHICS="post off@100;post on@140": sets those graphics settings (lines of
/// `graphics.cfg`, `,` apart for several at once) at those frames, as the menu would.
fn settings(mut frame: Local<u32>, graphics: Option<ResMut<crate::graphics::Graphics>>) {
    *frame += 1;
    let (Ok(spec), Some(mut graphics)) = (std::env::var("GRAPHICS"), graphics) else {
        return;
    };
    for one in spec.split(';') {
        let (lines, at) = one.rsplit_once('@').expect("GRAPHICS: settings@frame");
        if at.parse::<u32>().expect("GRAPHICS: a frame") == *frame {
            let wanted = graphics.with(&lines.replace(',', "\n"));
            warn!("GRAPHICS {lines} at frame {}", *frame);
            if *graphics != wanted {
                *graphics = wanted;
            }
        }
    }
}

/// TIME="night" (`day`, `dusk`, `night`, a time as `17:30`, or `server`): holds that time of
/// day from the start in place of the server's (`grade::Fixed`; players can't);
/// `TIME="night@100;server@108"` sets each at that frame instead.
fn time_of_day(mut frame: Local<u32>, fixed: Option<ResMut<crate::grade::Fixed>>) {
    use crate::grade::Held;
    *frame += 1;
    let (Ok(spec), Some(mut fixed)) = (std::env::var("TIME"), fixed) else {
        return;
    };
    for one in spec.split(';') {
        let (name, at) = match one.rsplit_once('@') {
            Some((name, at)) => (name, at.parse::<u32>().expect("TIME: a frame")),
            None => (one, 1),
        };
        if at != *frame {
            continue;
        }
        fixed.0 = match name.trim() {
            "day" => Some(Held::DAY),
            "dusk" => Some(Held::DUSK),
            "night" => Some(Held::NIGHT),
            "server" => None,
            other => {
                let time = other.split_once(':').and_then(|(h, m)| {
                    let (h, m): (f32, f32) = (h.parse().ok()?, m.parse().ok()?);
                    Some(h + m / 60.0)
                });
                match time {
                    Some(hour) => Some(Held::at((hour / 24.0 - 0.25).rem_euclid(1.0))),
                    None => panic!("TIME: day, dusk, night, hh:mm or server, not {other}"),
                }
            }
        };
        warn!("TIME {name} at frame {}", *frame);
    }
}

/// GHOST=1: our car is a ghost (as stopped at a shop: half transparent, to the others too).
fn ghost(wants: Option<ResMut<crate::net::WantsGhost>>) {
    if let (Ok(_), Some(mut wants)) = (std::env::var("GHOST"), wants) {
        wants.0 = true;
    }
}

/// WATER="simple|detailed": the water's level of detail (the graphics setting).
fn water_detail(graphics: Option<ResMut<crate::graphics::Graphics>>) {
    let (Ok(spec), Some(mut graphics)) = (std::env::var("WATER"), graphics) else {
        return;
    };
    let wanted = match spec.as_str() {
        "simple" => crate::graphics::Buildings::Simple,
        _ => crate::graphics::Buildings::Detailed,
    };
    if graphics.water != wanted {
        graphics.water = wanted;
    }
}

/// MESHES="from,to": counts the meshes marked changed each frame (`Changed<Mesh3d>`,
/// what bevy extracts and prepares again, `prepared_mesh_producer`) over those frames,
/// by material, and the meshes moved (`Changed<GlobalTransform>`: a moved part, or one
/// whose car moved) that some view sees (extracted again too) and those none sees, and
/// logs at `to` the means a frame and the most in one ("MESHES …").
#[allow(clippy::type_complexity)]
fn meshes_changed(
    changed: Query<MeshKind, Changed<Mesh3d>>,
    moved: Query<(MeshKind, &ViewVisibility), (Changed<GlobalTransform>, With<Mesh3d>)>,
    mut frame: Local<u32>,
    mut sums: Local<([u64; 6], u64, u32, [u64; 6], u64)>,
) {
    *frame += 1;
    let Ok(spec) = std::env::var("MESHES") else {
        return;
    };
    let v: Vec<u32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    let (from, to) = (v[0], v[1]);
    if *frame < from || *frame > to {
        return;
    }
    let kind = |(sway, crop, water, car, standard): (bool, bool, bool, bool, bool)| {
        [sway, crop, water, car, standard]
            .iter()
            .position(|&b| b)
            .unwrap_or(5)
    };
    let mut counts = [0u64; 6];
    for k in &changed {
        counts[kind(k)] += 1;
    }
    for (k, seen) in &moved {
        if seen.get() {
            sums.3[kind(k)] += 1;
        } else {
            sums.4 += 1;
        }
    }
    let all: u64 = counts.iter().sum();
    for (s, c) in sums.0.iter_mut().zip(counts) {
        *s += c;
    }
    sums.1 = sums.1.max(all);
    sums.2 += 1;
    if *frame == to {
        let n = sums.2.max(1) as f64;
        let [sway, crop, water, car, standard, other] = sums.0.map(|s| s as f64 / n);
        let [m_sway, m_crop, m_water, m_car, m_standard, m_other] = sums.3.map(|s| s as f64 / n);
        warn!(
            "MESHES frames {from}..{to}: changed a frame {:.1} (trees {sway:.1}, crops {crop:.1}, water {water:.1}, cars {car:.1}, standard {standard:.1}, other {other:.1}), the most {}; moved and seen a frame {:.1} (trees {m_sway:.1}, crops {m_crop:.1}, water {m_water:.1}, cars {m_car:.1}, standard {m_standard:.1}, other {m_other:.1}), moved unseen {:.1}",
            sway + crop + water + car + standard + other,
            sums.1,
            m_sway + m_crop + m_water + m_car + m_standard + m_other,
            sums.4 as f64 / n,
        );
    }
}

/// A mesh's material, for `meshes_changed`: trees, crops, water, cars, standard.
type MeshKind = (
    Has<MeshMaterial3d<crate::wind::SwayMaterial>>,
    Has<MeshMaterial3d<crate::crops::CropMaterial>>,
    Has<MeshMaterial3d<crate::water::WaterMaterial>>,
    Has<MeshMaterial3d<crate::visuals::CarMaterial>>,
    Has<MeshMaterial3d<StandardMaterial>>,
);

/// The `MESHES` frames' range, if it's set.
fn meshes_frames() -> Option<(u32, u32)> {
    let spec = std::env::var("MESHES").ok()?;
    let v: Vec<u32> = spec.split(',').map(|s| s.parse().unwrap()).collect();
    Some((v[0], v[1]))
}

/// MESHES (as `meshes_changed`): the meshes some view sees a frame, by the chunks' layer
/// (`scenery::Layer`), car parts (the cars' material) and the others, logged at `to`
/// ("VISIBLE …").
#[allow(clippy::type_complexity)]
fn meshes_visible(
    meshes: Query<
        (
            &ViewVisibility,
            Option<&crate::scenery::Layer>,
            Has<MeshMaterial3d<crate::visuals::CarMaterial>>,
        ),
        With<Mesh3d>,
    >,
    mut frame: Local<u32>,
    mut sums: Local<(Vec<u64>, u32)>,
) {
    *frame += 1;
    let Some((from, to)) = meshes_frames() else {
        return;
    };
    if *frame < from || *frame > to {
        return;
    }
    let layers = crate::scenery::Layer::ALL.len();
    // The layers, then car parts, then the others.
    sums.0.resize(layers + 2, 0);
    for (seen, layer, car) in &meshes {
        if !seen.get() {
            continue;
        }
        let k = match (layer, car) {
            (Some(&layer), _) => layer as usize,
            (None, true) => layers,
            (None, false) => layers + 1,
        };
        sums.0[k] += 1;
    }
    sums.1 += 1;
    if *frame == to {
        let n = f64::from(sums.1.max(1));
        let mean = |k: usize| sums.0[k] as f64 / n;
        let mut line = String::new();
        for layer in crate::scenery::Layer::ALL {
            line += &format!("{layer:?} {:.1}, ", mean(layer as usize));
        }
        warn!(
            "VISIBLE frames {from}..{to}: meshes seen a frame {:.1}: {line}car parts {:.1}, \
             other {:.1}",
            sums.0.iter().sum::<u64>() as f64 / n,
            mean(layers),
            mean(layers + 1),
        );
    }
}

/// MESHES, in the render world: the draws a frame of the main pass's opaque phase, its
/// alpha-masked one, the blended (sorted) one and the shadow maps' (all views, every
/// cascade), and the meshes they draw, logged at `to` with the most draws in a frame
/// ("DRAWS …"). A binned phase's
/// draws are its bins (each at least one draw: without storage buffers a bin of several
/// entities splits where their uniforms cross a buffer's batch) and unbatchable
/// entities (one each).
#[allow(clippy::type_complexity)]
fn draws(
    opaque: Res<
        bevy::render::render_phase::ViewBinnedRenderPhases<bevy::core_pipeline::core_3d::Opaque3d>,
    >,
    masked: Res<
        bevy::render::render_phase::ViewBinnedRenderPhases<
            bevy::core_pipeline::core_3d::AlphaMask3d,
        >,
    >,
    blended: Res<
        bevy::render::render_phase::ViewSortedRenderPhases<
            bevy::core_pipeline::core_3d::Transparent3d,
        >,
    >,
    shadows: Res<bevy::render::render_phase::ViewBinnedRenderPhases<bevy::pbr::Shadow>>,
    mut frame: Local<u32>,
    mut sums: Local<([u64; 4], [u64; 4], [u64; 4], u32)>,
) {
    /// A binned phase's draws and the entities drawn, over all its views.
    fn binned<P: bevy::render::render_phase::BinnedPhaseItem>(
        phases: &bevy::render::render_phase::ViewBinnedRenderPhases<P>,
    ) -> (u64, u64) {
        let (mut draws, mut entities) = (0, 0);
        for phase in phases.values() {
            let bins = (phase.batchable_meshes.values()).map(|bin| bin.entities().len());
            let single = (phase.unbatchable_meshes.values()).map(|u| u.entities.len());
            let others = phase.multidrawable_meshes.len() + phase.non_mesh_items.len();
            draws += bins.clone().filter(|&n| n > 0).count() + single.clone().sum::<usize>();
            draws += others;
            entities += bins.sum::<usize>() + single.sum::<usize>() + others;
        }
        (draws as u64, entities as u64)
    }
    *frame += 1;
    let Some((from, to)) = meshes_frames() else {
        return;
    };
    if *frame < from || *frame > to {
        return;
    }
    let blended_items: u64 = blended.values().map(|p| p.items.len() as u64).sum();
    let now = [
        binned(&opaque),
        binned(&masked),
        (blended_items, blended_items),
        binned(&shadows),
    ];
    for (k, (draws, entities)) in now.into_iter().enumerate() {
        sums.0[k] += draws;
        sums.1[k] = sums.1[k].max(draws);
        sums.2[k] += entities;
    }
    sums.3 += 1;
    if *frame == to {
        let n = f64::from(sums.3.max(1));
        let line = ["opaque", "alpha mask", "blended", "shadows"]
            .iter()
            .enumerate()
            .map(|(k, name)| {
                format!(
                    "{name} {:.1} ({}) of {:.1} meshes",
                    sums.0[k] as f64 / n,
                    sums.1[k],
                    sums.2[k] as f64 / n
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        warn!("DRAWS frames {from}..{to} a frame (the most): {line}");
    }
}

/// What each of the sun's cascades for the main camera draws this frame (`MESHES`): the
/// meshes, by what they are (`CASTERS`).
#[derive(Resource, Clone, Default, bevy::render::extract_resource::ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
struct Casters(Vec<Vec<(usize, AssetId<Mesh>)>>);

/// What casts: the houses, the trees, the chunks' other casters, cars, the rest.
const CASTERS: [&str; 5] = ["houses", "trees", "chunks' rest", "cars", "other"];

#[allow(clippy::type_complexity)]
fn casters_seen(
    suns: Query<&bevy::camera::visibility::CascadesVisibleEntities>,
    cameras: Query<Entity, crate::mirrors::MainView>,
    meshes: Query<(
        &Mesh3d,
        Option<&crate::scenery::Layer>,
        Has<MeshMaterial3d<crate::visuals::CarMaterial>>,
    )>,
    mut casters: ResMut<Casters>,
) {
    use crate::scenery::Layer;
    casters.0.clear();
    let (Some(sun), Some(camera)) = (suns.iter().next(), cameras.iter().next()) else {
        return;
    };
    for cascade in sun.entities.get(&camera).into_iter().flatten() {
        let kinds = meshes.iter_many(&cascade.entities).flatten();
        casters.0.push(
            kinds
                .map(|(mesh, layer, car)| {
                    let kind = match (layer, car) {
                        (Some(Layer::SimpleHouses | Layer::HouseCasters), _) => 0,
                        (Some(Layer::Trees), _) => 1,
                        (Some(_), _) => 2,
                        (None, true) => 3,
                        (None, false) => 4,
                    };
                    (kind, mesh.id())
                })
                .collect(),
        );
    }
}

/// By cascade the casters and their triangles, the triangles by kind, the most in a frame, the
/// frames.
type CasterSums = (Vec<[u64; 2]>, [u64; 5], u64, u32);

/// MESHES, in the render world: the casters the sun's cascades draw for the main camera and
/// their triangles, a frame, logged at `to` with the most triangles in a frame ("CASTERS …").
fn casters_drawn(
    casters: Option<Res<Casters>>,
    meshes: Res<bevy::render::render_asset::RenderAssets<bevy::render::mesh::RenderMesh>>,
    mut frame: Local<u32>,
    mut sums: Local<CasterSums>,
) {
    use bevy::render::mesh::RenderMeshBufferInfo;
    *frame += 1;
    let (Some((from, to)), Some(casters)) = (meshes_frames(), casters) else {
        return;
    };
    if *frame < from || *frame > to {
        return;
    }
    let cascades = casters.0.len().max(sums.0.len());
    sums.0.resize(cascades, [0; 2]);
    let mut all = 0;
    for (k, cascade) in casters.0.iter().enumerate() {
        for &(kind, mesh) in cascade {
            let triangles = meshes.get(mesh).map_or(0, |mesh| match mesh.buffer_info {
                RenderMeshBufferInfo::Indexed { count, .. } => u64::from(count) / 3,
                RenderMeshBufferInfo::NonIndexed => u64::from(mesh.vertex_count) / 3,
            });
            sums.0[k][0] += 1;
            sums.0[k][1] += triangles;
            sums.1[kind] += triangles;
            all += triangles;
        }
    }
    sums.2 = sums.2.max(all);
    sums.3 += 1;
    if *frame == to {
        let n = f64::from(sums.3.max(1));
        let cascades: Vec<String> = (sums.0.iter())
            .map(|&[count, triangles]| {
                format!(
                    "{:.1} of {:.1} k",
                    count as f64 / n,
                    triangles as f64 / n / 1e3
                )
            })
            .collect();
        let kinds: Vec<String> = (CASTERS.iter().zip(sums.1))
            .map(|(name, triangles)| format!("{name} {:.1} k", triangles as f64 / n / 1e3))
            .collect();
        let total: u64 = sums.0.iter().map(|c| c[1]).sum();
        warn!(
            "CASTERS frames {from}..{to} a frame: {:.1} k triangles (the most {:.1} k); by \
             cascade {}; {}",
            total as f64 / n / 1e3,
            sums.2 as f64 / 1e3,
            cascades.join(", "),
            kinds.join(", ")
        );
    }
}

/// WEBGL=1: the GPU's limits cut to WebGL 2's (no storage buffers or compute shaders;
/// the textures keep the GPU's sizes), so bevy takes the browser's paths natively: no
/// GPU preprocessing, mesh data in uniform buffers. (Bevy's own
/// `WGPU_SETTINGS_PRIO=webgl2` also drops the GPU's features, which the `profile`
/// feature's GPU timings need.) Buffers keep the GPU's size limit. Logs every frame the
/// mesh allocator's metadata slabs and the mesh bind groups made ("WEBGL …", see "Bevy
/// patched" in the `visuals` skill).
pub fn webgl_limits(plugins: bevy::app::PluginGroupBuilder) -> bevy::app::PluginGroupBuilder {
    use bevy::render::settings::{WgpuLimits, WgpuSettings};
    if std::env::var("WEBGL").is_err() {
        return plugins;
    }
    // (Natively the vertex data shares slabs, the browser's has a buffer each: no
    // limit on a buffer's size.)
    let limits = WgpuLimits {
        max_buffer_size: u64::MAX,
        ..WgpuLimits::downlevel_webgl2_defaults().using_resolution(WgpuLimits::default())
    };
    plugins.set(bevy::render::RenderPlugin {
        render_creation: WgpuSettings {
            constrained_limits: Some(limits),
            ..default()
        }
        .into(),
        ..default()
    })
}

/// The render world's part of `WEBGL` (see `webgl_limits`), `MESHBG`, and `MESHES`' draws.
pub struct WebglPlugin;
impl Plugin for WebglPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("MESHBG").is_ok() {
            app.add_systems(First, mesh_bind_groups);
        }
        if std::env::var("MESHES").is_ok()
            && let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp)
        {
            render.add_systems(
                bevy::render::Render,
                (draws, casters_drawn).in_set(bevy::render::RenderSystems::PrepareBindGroups),
            );
            app.init_resource::<Casters>()
                .add_plugins(bevy::render::extract_resource::ExtractResourcePlugin::<
                    Casters,
                >::default())
                .add_systems(Last, casters_seen);
        }
        if std::env::var("PIPELINES").is_ok()
            && let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp)
        {
            render.add_systems(
                bevy::render::Render,
                pipelines.in_set(bevy::render::RenderSystems::Cleanup),
            );
        }
        if std::env::var("WEBGL").is_err() {
            return;
        }
        if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render.add_systems(
                bevy::render::Render,
                count_slabs
                    .in_set(bevy::render::RenderSystems::PrepareBindGroups)
                    .after(bevy::pbr::prepare_mesh_bind_groups),
            );
        }
    }
}

/// PIPELINES: every frame that put new pipelines into bevy's cache (each compiled once,
/// on the web at once, in the frame), how many and which (label and fragment shader),
/// and how many there are ("PIPELINES frame …").
fn pipelines(
    cache: Res<bevy::render::render_resource::PipelineCache>,
    mut known: Local<usize>,
    mut frame: Local<u32>,
) {
    use bevy::render::render_resource::PipelineDescriptor;
    *frame += 1;
    let all: Vec<_> = cache.pipelines().collect();
    if all.len() <= *known {
        return;
    }
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for pipeline in &all[*known..] {
        let shader = |h: &Handle<bevy::shader::Shader>| {
            h.path()
                .map_or_else(|| format!("{:?}", h.id()), |p| p.to_string())
        };
        let kind = match &pipeline.descriptor {
            PipelineDescriptor::RenderPipelineDescriptor(d) => format!(
                "{} {}",
                d.label.as_deref().unwrap_or("?"),
                d.fragment
                    .as_ref()
                    .map_or(String::new(), |f| shader(&f.shader))
            ),
            PipelineDescriptor::MeshPipelineDescriptor(d) => format!(
                "mesh {} {}",
                d.label.as_deref().unwrap_or("?"),
                d.fragment
                    .as_ref()
                    .map_or(String::new(), |f| shader(&f.shader))
            ),
            PipelineDescriptor::ComputePipelineDescriptor(d) => {
                format!("compute {}", d.label.as_deref().unwrap_or("?"))
            }
        };
        *kinds.entry(kind).or_default() += 1;
    }
    let list: Vec<String> = kinds.iter().map(|(k, n)| format!("{n}x {k}")).collect();
    warn!(
        "PIPELINES frame {}: {} new, {} in all: {}",
        *frame,
        all.len() - *known,
        all.len(),
        list.join("; ")
    );
    *known = all.len();
}

fn count_slabs(
    allocator: Res<bevy::render::mesh::allocator::MeshAllocator>,
    mut frame: Local<u32>,
    mut made: Local<u64>,
) {
    *frame += 1;
    let total = bevy::pbr::mesh_bind_groups_made();
    warn!(
        "WEBGL frame {}: {} metadata slabs, {} mesh bind groups made",
        *frame,
        allocator.metadata_slabs().count(),
        total - *made
    );
    *made = total;
}

/// MESHBG="every[@frame][;kept@frame…]": the mesh bind groups made again every frame, as
/// upstream bevy does, from the start or from that frame (`kept`: kept again while their
/// buffers stay, as normal). With `STEP=…,0@frame` (time stopped) and `ALSO`, shots of
/// the same frame drawn both ways must be the same ("Bevy patched" in the `visuals`
/// skill).
fn mesh_bind_groups(mut frame: Local<u32>) {
    *frame += 1;
    let spec = std::env::var("MESHBG").unwrap();
    for one in spec.split(';') {
        let (how, at) = one.split_once('@').unwrap_or((one, "1"));
        if at.parse::<u32>().unwrap() == *frame {
            bevy::pbr::remake_mesh_bind_groups_every_frame(how == "every");
        }
    }
}

/// SKY="fog" (a weather state, `weather::Kind::parse`, or `server`): the sky, the light
/// and the fog show that weather from the start in place of the server's
/// (`weather::look::Held`; players can't); `SKY="fog@100;server@120"` sets each at that
/// frame instead (the shown weather eases over a second or two).
fn sky_weather(mut frame: Local<u32>, held: Option<ResMut<crate::weather::look::Held>>) {
    *frame += 1;
    let (Ok(spec), Some(mut held)) = (std::env::var("SKY"), held) else {
        return;
    };
    for one in spec.split(';') {
        let (name, at) = match one.rsplit_once('@') {
            Some((name, at)) => (name, at.parse::<u32>().expect("SKY: a frame")),
            None => (one, 1),
        };
        if at != *frame {
            continue;
        }
        held.0 = match name.trim() {
            "server" => None,
            other => Some(
                crate::weather::Kind::parse(other)
                    .unwrap_or_else(|| panic!("SKY: a weather state or server, not {other}")),
            ),
        };
        warn!("SKY {name} at frame {}", *frame);
    }
}
