//! Joining on a streamed map: the layer and groups fetched (`map_stream`), the car
//! placed and held only where the map round it is here, files that don't come or read
//! asked for again, the files over real HTTP.

use crate::maths;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::*;
use crate::net::map_stream::{MapFiles, Rings, Stats};
use crate::terrain::stream::tests::baunach_to_breitengussbach;
use crate::terrain::stream::{self, Split};

/// A split map's files by their path under the map's URL (`folder/file`).
fn files_of(split: &Split) -> HashMap<String, Vec<u8>> {
    let folder = stream::folder(split.fingerprint);
    let mut files = HashMap::new();
    files.insert(format!("{folder}/{}", stream::LAYER), split.layer.clone());
    for (g, file) in &split.groups {
        files.insert(format!("{folder}/{}", stream::group_file(*g)), file.clone());
    }
    files
}

/// The files in memory, answered at once.
fn memory(files: HashMap<String, Vec<u8>>) -> MapFiles {
    MapFiles(Arc::new(move |path: &str| {
        (files.get(path).cloned()).ok_or_else(|| format!("{path}: not found"))
    }))
}

/// A server on `terrain` (its map's files at `/map`), players starting at `spawn`.
fn streaming_server(listener: &LoopbackListener, terrain: Terrain, spawn: Vec2) -> App {
    let mut app = app_on(terrain);
    let mut server = Server::new(listener.clone())
        .with_spawn(Spawn {
            at: spawn,
            heading: None,
        })
        .with_map_url("/map");
    server.trust_placements = true;
    app.add_plugins(ServerPlugin).insert_resource(server);
    app
}

/// A player joining as the game's "Join server" does (on no map: told the server's, it
/// streams it from `files`), placed at `at` facing `yaw` once in.
fn streamed_player(
    listener: &LoopbackListener,
    name: &str,
    files: MapFiles,
    (at, yaw): (Vec2, f32),
) -> App {
    let connection = Connection::join(listener.connect(), name, "", "localhost");
    let mut app = app_on(Terrain::empty());
    app.add_systems(Update, crate::looks::show_cars)
        .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
        .init_resource::<crate::input::WheelInput>()
        .insert_resource(Placing::at(at, yaw))
        .insert_resource(files)
        .insert_resource(connection)
        // (The chunks' builder, as the game's scenery starts it: it makes the map's
        // collision boxes near the car.)
        .insert_resource(crate::scenery::worker::Builders::on_thread());
    app
}

fn our_car(app: &mut App) -> Option<Car> {
    let mut cars = app.world_mut().query::<&Car>();
    cars.iter(app.world()).next().cloned()
}

fn stats(app: &App) -> Stats {
    connection(app).stream_stats().expect("streamed")
}

fn holding(app: &App) -> bool {
    app.world().resource::<predict::Prediction>().holding()
}

/// A path along roads running on into each other from road `r`'s first point (as far as
/// `most` m).
fn chain(terrain: &Terrain, r: usize, most: f32) -> Vec<Vec2> {
    let mut points: Vec<Vec2> = Vec::new();
    let (mut road, mut forward) = (r, true);
    let mut seen = vec![r];
    loop {
        let rd = &terrain.roads[road];
        let mut p = rd.points.clone();
        if !forward {
            p.reverse();
        }
        points.extend(p);
        let length: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        match rd.runs_into[usize::from(forward)] {
            Some((next, end)) if length < most && !seen.contains(&next) => {
                seen.push(next);
                road = next;
                forward = end == 0;
            }
            _ => break,
        }
    }
    points
}

/// Gerach's longest carriageway of the motorway (one way, gently curving, kilometres
/// long, the way it goes), a point a metre or so.
fn motorway(terrain: &Terrain) -> Vec<Vec2> {
    let start = (0..terrain.roads.len())
        .filter(|&r| terrain.roads[r].class == crate::terrain::RoadClass::Motorway)
        .max_by_key(|&r| chain(terrain, r, 5000.0).len())
        .unwrap();
    chain(terrain, start, 5000.0)
}

/// The yaw facing from `a` to `b` (`car::heading`'s).
fn yaw(a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    maths::atan2(-d.x, -d.y)
}

/// Where a test driver is along a path, and the gear it last shifted at (and when).
#[derive(Default)]
struct Driving {
    at: usize,
    shifted: usize,
}

/// A test's driver along `path` at about `speed` m/s: steering for a point ahead, the
/// throttle to hold the speed, shifting up as it goes.
fn drive(app: &mut App, path: &[Vec2], speed: f32, driving: &mut Driving, frame: usize) {
    let Some(car) = our_car(app) else {
        return;
    };
    let here = car.body.position.xz();
    let ahead = (driving.at..(driving.at + 200).min(path.len()))
        .min_by(|&a, &b| path[a].distance(here).total_cmp(&path[b].distance(here)))
        .unwrap_or(driving.at);
    driving.at = ahead;
    let target = path[(ahead + 20).min(path.len() - 1)];
    let steer = crate::sim::steer_straight(&car, yaw(here, target));
    let going = car.forward_speed();
    let thresholds = [0.0, 9.0, 15.0, 21.0, 27.0];
    let gear = car.drivetrain.gear.max(0) as usize;
    let shift = gear >= 1
        && gear < thresholds.len()
        && going > thresholds[gear]
        && frame > driving.shifted + 60;
    if shift {
        driving.shifted = frame;
    }
    let mut wheel = app.world_mut().resource_mut::<crate::input::WheelInput>();
    wheel.steer = Some(steer);
    wheel.throttle = Some(if going < speed { 0.7 } else { 0.0 });
    wheel.brake = Some(0.0);
    wheel.shift_up = shift;
}

/// Corrections of a player's car since it was placed (the prediction's counts are per
/// log; summed across them).
#[derive(Default)]
struct Corrections {
    last: (usize, usize),
    total: (usize, usize),
}

impl Corrections {
    fn see(&mut self, app: &App) {
        let now = app.world().resource::<predict::Prediction>().corrections();
        if now.1 < self.last.1 {
            self.last = (0, 0);
        }
        self.total.0 += now.0 - self.last.0;
        self.total.1 += now.1 - self.last.1;
        self.last = now;
    }
}

/// Two players on Gerach's server: Anna on the whole map, Ben joining as the game does,
/// streaming it. Ben is placed only once the map round him is here, drives along the
/// motorway across several groups never held (the groups ahead come in time), and his
/// game agrees with the server's car as Anna's does; the groups behind him go. It prints
/// what the frames took of the groups going into the map (`Stats::stepped`, the longest
/// frame's steps; `longest`, putting a batch in place).
#[test]
fn a_streamed_player_drives_across_groups_as_one_on_the_whole_map() {
    let (gerach, split) = crate::terrain::stream::tests::gerach();
    let path = motorway(gerach);
    // Anna 1.6 km ahead on the same carriageway: the two never meet or see each other.
    let along = |m: usize| (path[m], yaw(path[m], path[m + 10]));
    let (ben_at, anna_at) = (along(50), along(1650));
    let listener = LoopbackListener::default();
    let mut server = streaming_server(&listener, gerach.clone(), ben_at.0);
    let mut anna = player_facing(listener.connect(), "Anna", anna_at, gerach.clone());
    let mut ben = streamed_player(&listener, "Ben", memory(files_of(split)), ben_at);
    // Rings smaller than the game's, so a kilometre leaves groups behind.
    ben.insert_resource(Rings {
        load: 400.0,
        evict: 600.0,
        hold: 50.0,
    });
    for app in [&mut anna, &mut ben] {
        teleport(app, move |car| {
            let engine = car.setup.engine.clone();
            car.drivetrain.shift_to(&engine, 1);
        });
    }
    let mut all = [&mut server, &mut anna, &mut ben];
    // Ben's car only where the map is here round it.
    let mut frames = 0;
    let waited = std::time::Instant::now();
    while our_car(all[2]).is_none() || connection(all[2]).your_car.is_some() {
        run(&mut all, 1);
        frames += 1;
        // (The layer is read on a thread, in real time.)
        std::thread::sleep(Duration::from_millis(1));
        assert!(
            waited.elapsed().as_secs() < 30,
            "Ben's car wasn't placed: {:?}, {:?}, streamed {}, groups here {:?}, told {:?}, \
             progress {:?}",
            connection(all[2]).status,
            connection(all[2]).stream_stats(),
            all[2].world().resource::<Terrain>().is_streamed(),
            all[2].world().resource::<Terrain>().groups_here(),
            all[2].world().resource::<predict::Prediction>().told_at(),
            connection(all[2]).map_progress(),
        );
        if let Some(car) = our_car(all[2]) {
            let p = car.body.position;
            assert!(all[2].world().resource::<Terrain>().settled(p.xz(), 50.0));
        }
    }
    run(&mut all, 30);
    let joined = stats(all[2]);
    let (bytes, groups) = joined.placed.expect("placed");
    println!(
        "Ben placed after {frames} frames: {bytes} bytes ({} of them the layer), {groups} \
         groups",
        split.layer.len()
    );
    let start = our_car(all[2]).unwrap().body.position.xz();
    assert!(
        start.distance(ben_at.0) < 5.0,
        "{start} not at {}",
        ben_at.0
    );
    let first = all[2].world().resource::<Terrain>().groups_near(start, 0.0);
    // Both drive along the motorway, a kilometre and more.
    let (mut a, mut b) = (Driving::default(), Driving::default());
    a.at = 1650;
    b.at = 50;
    let (mut anna_fixes, mut ben_fixes) = (Corrections::default(), Corrections::default());
    let mut frame = 0;
    while our_car(all[2]).unwrap().body.position.xz().distance(start) < 1300.0 {
        drive(all[1], &path, 25.0, &mut a, frame);
        drive(all[2], &path, 25.0, &mut b, frame);
        run(&mut all, 1);
        frame += 1;
        assert!(frame < 6000, "Ben didn't get far");
        assert!(!holding(all[2]), "Ben held at frame {frame}");
        anna_fixes.see(all[1]);
        ben_fixes.see(all[2]);
        let y = our_car(all[2]).unwrap().body.position.y;
        assert!(y > -100.0, "Ben fell to {y}");
    }
    let s = stats(all[2]);
    println!(
        "Ben drove {frame} frames; Anna's corrections {:?}, Ben's {:?} (corrected, compared); \
         streaming {s:?}",
        anna_fixes.total, ben_fixes.total
    );
    assert!(ben_fixes.total.1 > 100, "{:?}", ben_fixes.total);
    assert!(
        ben_fixes.total.0 <= anna_fixes.total.0,
        "Ben's game went its own way: {:?} against Anna's {:?}",
        ben_fixes.total,
        anna_fixes.total
    );
    let terrain = all[2].world().resource::<Terrain>();
    assert!(s.evicted > 0 && s.groups > groups + 3, "{s:?}");
    for g in first {
        assert!(
            !terrain.group_here(g),
            "the start's group {g} is still here"
        );
    }
    // Anna drove as far.
    let anna_car = our_car(all[1]).unwrap();
    assert!(anna_car.body.position.xz().distance(anna_at.0) > 1000.0);
}

/// A source whose groups come only while `open`, counting what's asked.
fn gated(
    files: HashMap<String, Vec<u8>>,
    open: Arc<AtomicBool>,
    asked: Arc<AtomicUsize>,
) -> MapFiles {
    MapFiles(Arc::new(move |path: &str| {
        let layer = path.ends_with(stream::LAYER);
        if !layer {
            asked.fetch_add(1, Ordering::Relaxed);
            if !open.load(Ordering::Relaxed) {
                return Err(format!("{path}: 503"));
            }
        }
        (files.get(path).cloned()).ok_or_else(|| format!("{path}: not found"))
    }))
}

/// Moved by the server where the map isn't here (as a round's start does), our car holds
/// there, shown as the server has it and never stepped on missing ground, while the groups
/// don't come (asked again and again); once they do, it drives on, predicted again.
#[test]
fn the_car_holds_where_the_map_isnt_here_and_drives_on_once_it_is() {
    let (gerach, split) = crate::terrain::stream::tests::gerach();
    let path = motorway(gerach);
    let along = |m: usize| (path[m], yaw(path[m], path[m + 10]));
    let listener = LoopbackListener::default();
    let mut server = streaming_server(&listener, gerach.clone(), along(50).0);
    let (open, asked) = (
        Arc::new(AtomicBool::new(true)),
        Arc::new(AtomicUsize::new(0)),
    );
    let files = gated(files_of(split), open.clone(), asked.clone());
    let mut ben = streamed_player(&listener, "Ben", files, along(50));
    ben.insert_resource(Rings {
        load: 300.0,
        evict: 500.0,
        hold: 50.0,
    });
    let mut all = [&mut server, &mut ben];
    let waited = std::time::Instant::now();
    while our_car(all[1]).is_none() || connection(all[1]).your_car.is_some() {
        run(&mut all, 1);
        std::thread::sleep(Duration::from_millis(1));
        assert!(waited.elapsed().as_secs() < 30, "Ben's car wasn't placed");
    }
    run(&mut all, 60);
    assert!(!holding(all[1]));
    // Shut; the server puts the car 2.5 km on.
    open.store(false, Ordering::Relaxed);
    let (far, heading) = along(2550);
    assert!(!all[1].world().resource::<Terrain>().settled(far, 50.0));
    let height = gerach.ground(far.x, far.y, f32::INFINITY).height + 0.5;
    teleport(all[1], move |car| {
        car.body.position = Vec3::new(far.x, height, far.y);
        car.body.rotation = Quat::from_rotation_y(heading);
        car.body.velocity = Vec3::ZERO;
    });
    let before = asked.load(Ordering::Relaxed);
    for _ in 0..300 {
        run(&mut all, 1);
        let car = our_car(all[1]).unwrap();
        if car.body.position.xz().distance(far) < 5.0 {
            assert!(holding(all[1]), "stepped where the map isn't here");
            let driven = (all[1].world_mut())
                .query_filtered::<(), (With<Car>, With<crate::car::ServerDriven>)>()
                .iter(all[1].world())
                .count();
            assert_eq!(driven, 1, "held cars aren't stepped here");
        }
        assert!(car.body.position.y > -100.0, "on missing ground");
    }
    assert!(holding(all[1]));
    assert!(our_car(all[1]).unwrap().body.position.xz().distance(far) < 5.0);
    // Asked again (after waiting longer each time).
    let tries = asked.load(Ordering::Relaxed) - before;
    assert!(tries > 4, "{tries} asked");
    assert!(stats(all[1]).failures >= tries);
    // Open: the groups come, the car drives on, predicted as before.
    open.store(true, Ordering::Relaxed);
    let mut frames = 0;
    while holding(all[1]) {
        run(&mut all, 1);
        frames += 1;
        assert!(frames < 2400, "still held");
    }
    println!("held {frames} frames after the groups were let through");
    run(&mut all, 30);
    let mut fixes = Corrections::default();
    let mut driving = Driving {
        at: 2550,
        shifted: 0,
    };
    teleport(all[1], move |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 1);
    });
    run(&mut all, 5);
    for frame in 0..600 {
        drive(all[1], &path, 20.0, &mut driving, frame);
        run(&mut all, 1);
        fixes.see(all[1]);
    }
    let car = our_car(all[1]).unwrap();
    assert!(
        car.body.position.xz().distance(far) > 50.0,
        "didn't drive on"
    );
    assert!(!holding(all[1]));
    assert!(
        fixes.total.1 > 20 && fixes.total.0 == 0,
        "{:?}",
        fixes.total
    );
}

/// The tiny test map, parsed and split.
fn tiny() -> (Terrain, Split) {
    let terrain = Terrain::parse(&Terrain::tiny_file(0)).unwrap();
    let split = (Terrain::parse_whole(&Terrain::tiny_file(0))
        .unwrap()
        .split())
    .unwrap();
    (terrain, split)
}

/// A layer that doesn't come and a group that comes damaged are asked for again (no
/// panic), and the player joins and gets a car once they're whole.
#[test]
fn files_that_dont_come_or_read_are_fetched_again() {
    let (terrain, split) = tiny();
    let files = files_of(&split);
    let tries: Arc<std::sync::Mutex<HashMap<String, usize>>> = default();
    let counted = tries.clone();
    let source = MapFiles(Arc::new(move |path: &str| {
        let mut tries = counted.lock().unwrap();
        let n = tries.entry(path.to_string()).or_default();
        *n += 1;
        let file = (files.get(path).cloned()).ok_or_else(|| format!("{path}: not found"))?;
        match *n {
            // The layer: first not found, then cut short, then whole.
            1 if path.ends_with(stream::LAYER) => Err(format!("{path}: 404")),
            2 if path.ends_with(stream::LAYER) => Ok(file[..file.len() / 2].to_vec()),
            // A group: first damaged, then whole.
            1 => {
                let mut damaged = file;
                let middle = damaged.len() / 2;
                damaged[middle] ^= 0x55;
                damaged.truncate(middle + 3);
                Ok(damaged)
            }
            _ => Ok(file),
        }
    }));
    let listener = LoopbackListener::default();
    let mut server = streaming_server(&listener, terrain, Vec2::ZERO);
    let mut ben = streamed_player(&listener, "Ben", source, (Vec2::new(0.0, 20.0), 0.0));
    let mut all = [&mut server, &mut ben];
    let mut frames = 0;
    while our_car(all[1]).is_none() || connection(all[1]).your_car.is_some() {
        run(&mut all, 1);
        frames += 1;
        assert!(frames < 1200, "no car: {:?}", connection(all[1]).status);
    }
    run(&mut all, 30);
    assert!(joined(all[1]).is_some());
    let tries = tries.lock().unwrap();
    let layer = tries
        .iter()
        .find(|(p, _)| p.ends_with(stream::LAYER))
        .unwrap();
    assert_eq!(*layer.1, 3, "{tries:?}");
    assert!(tries.values().all(|&n| n <= 3), "{tries:?}");
    assert!(stats(all[1]).failures >= 3, "{:?}", stats(all[1]));
    assert!(
        our_car(all[1])
            .unwrap()
            .body
            .position
            .xz()
            .distance(Vec2::new(0.0, 20.0))
            < 5.0
    );
}

/// The server tells a player on another map where its files are (`MapIs`'s URL), even
/// without sending the file itself.
#[test]
fn the_server_says_where_its_maps_files_are() {
    use link::Link;
    let (terrain, _) = tiny();
    let print = terrain.fingerprint;
    let listener = LoopbackListener::default();
    let mut server = streaming_server(&listener, terrain, Vec2::ZERO);
    let mut page = listener.connect_from_browser();
    let hello = protocol::ToServer::Hello {
        protocol: protocol::PROTOCOL,
        map: 0,
        name: "Ben".into(),
        password: String::new(),
    };
    page.send(true, wire::encode(&hello));
    run(&mut [&mut server], 3);
    let told = wire::decode_with::<protocol::ToClient>(&page.receive().unwrap(), None).unwrap();
    assert_eq!(
        told,
        protocol::ToClient::MapIs {
            fingerprint: print,
            url: "/map".into(),
        }
    );
}

/// A tiny static file server (HTTP/1.1, GET only, a connection per request) serving
/// `root` on a free port of the loopback: its port.
fn http_server(root: std::path::PathBuf) -> u16 {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut request = String::new();
                reader.read_line(&mut request).ok()?;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).ok()?;
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let path = request
                    .split_whitespace()
                    .nth(1)?
                    .trim_start_matches("/maps/");
                let mut stream = &stream;
                match (!path.contains("..")).then(|| std::fs::read(root.join(path))) {
                    Some(Ok(body)) => {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: \
                             application/octet-stream\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        stream.write_all(head.as_bytes()).ok()?;
                        stream.write_all(&body).ok()?;
                    }
                    _ => {
                        let head = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: \
                                    close\r\n\r\n";
                        stream.write_all(head.as_bytes()).ok()?;
                    }
                }
                Some(())
            });
        }
    });
    port
}

/// The files over real HTTP (the native game's `ureq`), from the folder `server split`
/// writes: the player joins on the tiny map and gets a car.
#[test]
fn a_player_fetches_the_map_over_http() {
    let (terrain, split) = tiny();
    let dir = std::env::temp_dir().join(format!("car-sim-split-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    split.write(&dir).unwrap();
    let port = http_server(dir.clone());
    let listener = LoopbackListener::default();
    let mut server = streaming_server(&listener, terrain, Vec2::ZERO);
    let url = format!("http://127.0.0.1:{port}/maps");
    let gerach = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(gerach.with_map_url(url));
    let join = Connection::join(listener.connect(), "Ben", "", "localhost");
    let mut ben = app_on(Terrain::empty());
    ben.add_systems(Update, crate::looks::show_cars)
        .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
        .init_resource::<crate::input::WheelInput>()
        .init_resource::<Placing>()
        .insert_resource(join);
    let start = std::time::Instant::now();
    while our_car(&mut ben).is_none() {
        run(&mut [&mut server, &mut ben], 1);
        std::thread::sleep(Duration::from_millis(2));
        assert!(
            start.elapsed().as_secs() < 20,
            "{:?}",
            connection(&ben).status
        );
    }
    let s = stats(&ben);
    let total = split.layer.len() + split.groups.iter().map(|(_, f)| f.len()).sum::<usize>();
    assert_eq!((s.bytes, s.failures), (total, 0), "{s:?}");
    assert_eq!(
        ben.world().resource::<Terrain>().fingerprint,
        split.fingerprint
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
/// The user's stutter: driving streamed from Baunach towards Breitengüßbach with the
/// repo's shops and events on the map, the game's frames as groups come and go (the map's
/// rings as the game's). Each batch of groups put in place is a new `Terrain::revision`;
/// what follows it (here the shops' and events' markers, `shops::place`, `events::place`,
/// with the client's own) ran on that frame. Prints the longest frame of the streamed
/// player and the longest that put a batch in place (the groups go into the map a few
/// steps a frame, `Stats::stepped` the longest frame's); none may be long (every batch put
/// every shop again: some 400 ms). Timing: ignored, run on its own.
#[test]
#[ignore]
fn a_streamed_drive_through_baunach_has_no_long_frames() {
    let (gerach, _) = crate::terrain::stream::tests::gerach();
    drive_without_long_frames(
        "Baunach to Breitengüßbach",
        &baunach_to_breitengussbach(gerach),
        20.0,
    );
}

/// The same along the motorway's longest carriageway at motorway speed: groups come
/// quickest there, and its guard rails make a group's collision boxes the costliest.
/// Timing: ignored, run on its own.
#[test]
#[ignore]
fn a_streamed_drive_along_the_motorway_has_no_long_frames() {
    let (gerach, _) = crate::terrain::stream::tests::gerach();
    drive_without_long_frames("The motorway", &motorway(gerach), 40.0);
}

/// The longest frame a streamed player may take on these drives (ms): their longest
/// frames take about 3 ms here (the join's, a batch's), so this leaves room for a loaded
/// machine while a batch's work landing on one frame again shows (every shop put again
/// took some 400 ms).
const LONGEST_FRAME: f32 = 15.0;

/// A streamed player with the repo's shops and events put along `path` at `speed` (m/s)
/// every few frames, coasting between (as the shots' `DRIVE`: a test's driver doesn't keep
/// to the town's streets), waiting where the map isn't here yet as a car would. No frame
/// may take `LONGEST_FRAME` or more.
fn drive_without_long_frames(name: &str, path: &[Vec2], speed: f32) {
    let (gerach, split) = crate::terrain::stream::tests::gerach();
    let start = (path[30], yaw(path[30], path[40]));
    let listener = LoopbackListener::default();
    let mut server = streaming_server(&listener, gerach.clone(), start.0);
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(
        with.with_shops(crate::shops::parse(crate::shops::LIST).unwrap())
            .with_events(crate::events::parse(crate::events::LIST).unwrap()),
    );
    let mut ben = streamed_player(&listener, "Ben", memory(files_of(split)), start);
    ben.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<crate::map::MapMarks>()
        .init_resource::<crate::map::MapLegend>()
        .init_resource::<crate::shops::Shops>()
        .init_resource::<crate::shops::AtShop>()
        .init_resource::<crate::events::Events>()
        .add_systems(Update, (crate::shops::place, crate::events::place));
    let mut all = [&mut server, &mut ben];
    let waited = std::time::Instant::now();
    while our_car(all[1]).is_none() || connection(all[1]).your_car.is_some() {
        run(&mut all, 1);
        std::thread::sleep(Duration::from_millis(1));
        assert!(waited.elapsed().as_secs() < 60, "Ben's car wasn't placed");
    }
    run(&mut all, 30);
    let shops = all[1].world().resource::<crate::shops::Shops>().list.len();
    assert!(shops > 10, "the shops weren't put on the map: {shops}");
    let mut along = 30.0;
    let (mut longest, mut longest_batch) = ((0.0f32, 0), (0.0f32, 0));
    let (mut frame, mut batches) = (0, 0);
    while (along as usize) < path.len() - 20 {
        if frame % 10 == 0 {
            let i = along as usize;
            let (p, yaw) = (path[i], yaw(path[i], path[i + 10]));
            teleport(all[1], move |car| {
                car.place(gerach, p, yaw);
                car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
                car.parking_brake = false;
                let radii = [true, false].map(|front| car.setup.axle(front).tire.radius);
                for corner in &mut car.corners {
                    corner.omega = speed / radii[usize::from(!corner.front)];
                }
            });
        }
        if !holding(all[1]) {
            along += speed * FRAME as f32;
        }
        hand_over(&mut all);
        all[0].update();
        let revision = all[1].world().resource::<Terrain>().revision();
        let took = std::time::Instant::now();
        all[1].update();
        let took = took.elapsed().as_secs_f32() * 1000.0;
        see_rounds(&mut all);
        frame += 1;
        if took > longest.0 {
            longest = (took, frame);
        }
        if all[1].world().resource::<Terrain>().revision() != revision {
            batches += 1;
            if took > longest_batch.0 {
                longest_batch = (took, frame);
            }
        }
        assert!(frame < 40_000, "Ben didn't get there");
    }
    println!(
        "{name}: {frame} frames, {batches} batches put in place; the longest frame {:.1} ms \
         (frame {}), the longest with a batch {:.1} ms (frame {}); streaming {:?}",
        longest.0,
        longest.1,
        longest_batch.0,
        longest_batch.1,
        stats(all[1])
    );
    assert!(batches > 3, "few groups came: {batches}");
    assert!(
        longest.0 < LONGEST_FRAME,
        "frame {} took {:.0} ms",
        longest.1,
        longest.0
    );
}

/// A quick travel to where the map isn't here: the rocket hangs under its parachute
/// (its clock held, "Waiting for the ground below") while the groups round the point
/// don't come, and lands once they have, the car on the point.
#[test]
fn a_quick_travel_holds_under_the_parachute_until_the_map_is_here() {
    use crate::travel::{TravelPoint, flight};
    let (gerach, split) = crate::terrain::stream::tests::gerach();
    let path = motorway(gerach);
    let along = |m: usize| (path[m], yaw(path[m], path[m + 10]));
    let listener = LoopbackListener::default();
    let mut server = streaming_server(&listener, gerach.clone(), along(50).0);
    let (far, far_yaw) = along(2550);
    let point = TravelPoint {
        name: "Far".into(),
        at: far,
        heading: (-far_yaw.to_degrees()).rem_euclid(360.0),
    };
    let taken = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(taken.with_travel(vec![point]));
    let open = Arc::new(AtomicBool::new(true));
    let files = gated(files_of(split), open.clone(), Arc::new(AtomicUsize::new(0)));
    let mut ben = streamed_player(&listener, "Ben", files, along(50));
    ben.insert_resource(Rings {
        load: 300.0,
        evict: 500.0,
        hold: 50.0,
    });
    let mut all = [&mut server, &mut ben];
    let waited = std::time::Instant::now();
    while our_car(all[1]).is_none() || connection(all[1]).your_car.is_some() {
        run(&mut all, 1);
        std::thread::sleep(Duration::from_millis(1));
        assert!(waited.elapsed().as_secs() < 30, "Ben's car wasn't placed");
    }
    run(&mut all, 60);
    // Shut, and off.
    open.store(false, Ordering::Relaxed);
    assert!(!all[1].world().resource::<Terrain>().settled(far, 50.0));
    all[1].world_mut().resource_mut::<Connection>().travel_to(0);
    let rocket = |app: &mut App| {
        let ours = connection(app).car;
        (app.world_mut().query::<&RemoteCar>())
            .iter(app.world())
            .filter(|car| Some(car.id) == ours)
            .find_map(|car| car.latest().and_then(|state| state.rocket))
    };
    let notice = |app: &App| {
        (app.world().resource::<crate::car::Spectating>())
            .notice()
            .map(str::to_string)
    };
    let frames = ((flight::TRIP + 3.0) / FRAME as f32) as usize;
    run(&mut all, frames);
    let held = rocket(all[1]).expect("not flying");
    assert!(held.held && held.clock == flight::HOLD, "{held:?}");
    let told = notice(all[1]).unwrap();
    assert!(told.contains("Waiting for the ground"), "{told}");
    assert!(!connection(all[1]).trip_ready);
    // Open: the groups come, it lands on the point.
    open.store(true, Ordering::Relaxed);
    let mut frames = 0;
    while notice(all[1]).is_some() {
        run(&mut all, 1);
        frames += 1;
        assert!(frames < 3000, "still flying");
    }
    println!("landed {frames} frames after the groups were let through");
    assert!(connection(all[1]).trip_ready);
    run(&mut all, 60);
    let car = our_car(all[1]).unwrap();
    assert!(
        car.body.position.xz().distance(far) < 0.5,
        "{}",
        car.body.position
    );
    assert!(!holding(all[1]));
}
