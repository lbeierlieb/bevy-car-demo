//! Downloading the server's map, and the map cache.

use super::*;

/// An empty map cache folder of a test's own.
fn map_cache(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("car-sim-maps-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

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

fn joined(app: &mut App) -> bool {
    matches!(connection(app).status, Status::Joined { .. })
}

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
    // Looking for the map and reading it run on threads, in real time: frames run
    // meanwhile without counting (how many depends on how busy the machine is). Only the
    // download is held to simulated time.
    let start = std::time::Instant::now();
    while connection(&anna).status == Status::Joining {
        assert!(start.elapsed().as_secs() < 20, "took too long");
        let downloading = started.filter(|_| done.is_none());
        assert!(
            downloading.is_none_or(|started| ticks - started < 60 * 60),
            "downloaded too slowly"
        );
        if downloading.is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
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
