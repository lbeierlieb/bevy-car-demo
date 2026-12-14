//! The server's map, for a game on another (natively the built-in Gerach, on the web an
//! empty placeholder): the server answers its hello with `ToClient::MapIs` (the map's
//! fingerprint, size and piece size). The game looks for that map (natively the built-in
//! one, then the cache; on the web the cache), else asks the server for its pieces
//! (`ToServer::MapPiece`, a few at a time: `window`) and checks the whole against the
//! fingerprint. It reads the map, builds what's built from it once (houses and trees to
//! hit, the road network) off the main thread natively, caches a download that read
//! (natively a file per map, on the web in IndexedDB; the last `KEPT`), switches the world
//! to it (`switch`) and says hello again on it, which lets it in. A map that can't be read
//! ends the join with why (and goes from the cache). The server sends the pieces at most
//! `RATE` bytes a second, all downloads together (`server::send_map`).

use bevy::platform::time::Instant;
use bevy::prelude::*;

use super::client::{Connection, Status};
use super::protocol::{PROTOCOL, ToServer};
use crate::terrain::{Spawn, Terrain, fingerprint};
use crate::traffic::network::Network;

/// The pieces a server sends its map in (bytes): well under the largest message (1 MiB).
pub const PIECE: u32 = 256 << 10;
/// The least and the most pieces a game has asked for that haven't come yet (`window`;
/// the server queues at most twice `MOST_WINDOW` a player).
pub const WINDOW: u32 = 4;
pub const MOST_WINDOW: u32 = 16;
/// How many bytes of maps the server sends a second, all downloads together: a download
/// mustn't crowd out the states the players are sent.
pub const RATE: f64 = 4.0 * 1024.0 * 1024.0;
/// The largest map and piece a game takes (bytes; Gerach's map is 45.5 MiB, room to grow
/// while the native game takes it whole).
const MOST_SIZE: u32 = 192 << 20;
const MOST_PIECE: u32 = 1 << 19;
/// How many maps are kept in the cache (the latest used).
pub const KEPT: usize = 3;
/// Why a download is given up.
pub const DAMAGED: &str = "The map from the server was damaged on the way. Try joining again.";

/// Where a game finds maps besides the server: the built-in one (natively) and the cache.
/// The game's own unless an app (a test) puts another in.
#[derive(Resource, Clone)]
pub struct MapSources {
    /// Whether the built-in map counts (natively; there's none on the web).
    pub built_in: bool,
    /// The folder maps are cached in (natively; none: nothing cached). The web caches in
    /// IndexedDB.
    #[cfg(not(target_arch = "wasm32"))]
    pub cache: Option<std::path::PathBuf>,
}

// On the web, only `built_in` (false) is left.
#[cfg_attr(target_arch = "wasm32", allow(clippy::derivable_impls))]
impl Default for MapSources {
    fn default() -> Self {
        Self {
            built_in: cfg!(not(target_arch = "wasm32")),
            #[cfg(not(target_arch = "wasm32"))]
            cache: crate::storage::game_dir(crate::storage::Kind::Cache)
                .map(|dir| dir.join("maps")),
        }
    }
}

/// Getting the server's map, while joining.
pub struct Fetch {
    fingerprint: u64,
    size: u32,
    piece: u32,
    /// How many pieces may be asked for and not come yet (`window`).
    window: u32,
    /// The longest a frame took lately (s): the pieces that came are only seen, and more
    /// asked for, once a frame.
    frame: f64,
    stage: Stage,
}

/// How many pieces a game keeps asked for: enough that the server always has one to send
/// at `RATE` until the game next looks, a frame (`frame`, s) and a round trip (`rtt`, s)
/// later, whatever its frame rate (a few frames a second while a big map is shown or
/// loading); within `WINDOW` and `MOST_WINDOW`.
pub fn window(piece: u32, frame: f64, rtt: f64) -> u32 {
    let ahead = RATE * (2.0 * frame + rtt) / f64::from(piece.max(1));
    (ahead.ceil() as u32 + 1).clamp(WINDOW, MOST_WINDOW)
}

impl Fetch {
    /// The pieces to ask for now, to keep `window` asked for (counted as asked).
    fn next_asks(&mut self) -> std::ops::Range<u32> {
        let Stage::Downloading { bytes, asked } = &mut self.stage else {
            return 0..0;
        };
        let pieces = self.size.div_ceil(self.piece);
        let came = bytes.len() as u32 / self.piece;
        let first = *asked;
        *asked = pieces.min(came + self.window).max(first);
        first..*asked
    }
}

enum Stage {
    /// Told; nothing looked for yet.
    Told,
    /// Looking for it here (built in or cached).
    Finding(Task<Option<Vec<u8>>>),
    /// Asked the server for pieces up to `asked` (not counting it); what came so far.
    Downloading { bytes: Vec<u8>, asked: u32 },
    /// Reading it and building what's built from it.
    Loading(Task<Result<Loaded, String>>),
}

/// How far getting the server's map is, for the joining screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    Finding,
    /// Bytes come so far, of `size`.
    Downloading {
        done: u32,
        size: u32,
    },
    Loading,
    /// On a streamed map, our car waits for the ground round it: `here` of the `wanted`
    /// groups are here (`map_stream`).
    Ground {
        here: u32,
        wanted: u32,
    },
}

impl Fetch {
    pub fn progress(&self) -> Progress {
        match &self.stage {
            Stage::Told | Stage::Finding(_) => Progress::Finding,
            Stage::Downloading { bytes, .. } => Progress::Downloading {
                done: bytes.len() as u32,
                size: self.size,
            },
            Stage::Loading(_) => Progress::Loading,
        }
    }
}

/// The server said which map it has (`ToClient::MapIs`).
pub(super) fn told(connection: &mut Connection, fingerprint: u64, size: u32, piece: u32) {
    if connection.status != Status::Joining || connection.fetch.is_some() {
        return;
    }
    if size == 0 || size > MOST_SIZE || piece == 0 || piece > MOST_PIECE {
        fail(connection, "The server's map is too big.".to_string());
        return;
    }
    info!("The server's map is {fingerprint:016x} ({size} bytes)");
    connection.fetch = Some(Fetch {
        fingerprint,
        size,
        piece,
        window: WINDOW,
        frame: 0.0,
        stage: Stage::Told,
    });
}

/// A piece of the server's map came (`ToClient::MapPiece`): it must be the next one, as
/// long as a piece (the last one the rest). The next is asked for at once.
pub(super) fn piece(connection: &mut Connection, index: u32, piece: Vec<u8>) {
    let Some(fetch) = &mut connection.fetch else {
        return;
    };
    let Stage::Downloading { bytes, .. } = &mut fetch.stage else {
        return;
    };
    let next = bytes.len() as u32 / fetch.piece;
    let length = fetch.piece.min(fetch.size - bytes.len() as u32);
    if index != next || piece.len() as u32 != length {
        warn!(
            "Piece {index} of the server's map, {} bytes, wasn't the one due",
            piece.len()
        );
        fail(connection, DAMAGED.to_string());
        return;
    }
    bytes.extend_from_slice(&piece);
    connection.map_downloaded += piece.len();
    let ask = fetch.next_asks();
    for index in ask {
        connection.say(&ToServer::MapPiece { index });
    }
}

/// Gives up joining: `why`.
fn fail(connection: &mut Connection, why: String) {
    warn!("{why}");
    connection.fetch = None;
    connection.status = Status::Lost(why);
    connection.close();
}

/// Moves getting the server's map on: looks for it, asks for its pieces, checks, reads and
/// caches it, and once it's read, switches the world to it and says hello again.
pub(super) fn fetch_map(
    mut commands: Commands,
    mut connection: ResMut<Connection>,
    sources: Option<Res<MapSources>>,
    (time, terrain): (Res<Time<Real>>, Res<Terrain>),
) {
    let connection = &mut *connection;
    let Some(mut fetch) = connection.fetch.take() else {
        return;
    };
    // On it already, whole (a join that asked which map, `Connection::join`): hello again.
    if matches!(fetch.stage, Stage::Told)
        && terrain.fingerprint == fetch.fingerprint
        && !terrain.is_streamed()
    {
        let hello = ToServer::Hello {
            protocol: PROTOCOL,
            map: fetch.fingerprint,
            name: connection.name.clone(),
            password: connection.password.clone(),
        };
        connection.say(&hello);
        return;
    }
    let sources = sources.map_or_else(MapSources::default, |s| s.clone());
    let print = fetch.fingerprint;
    // Up at once, down over a few seconds.
    fetch.frame = (fetch.frame * 0.95).max(time.delta_secs_f64());
    let rtt = connection.rtt().map_or(0.1, |rtt| rtt.as_secs_f64());
    fetch.window = window(fetch.piece, fetch.frame, rtt);
    match &mut fetch.stage {
        Stage::Told => fetch.stage = Stage::Finding(find(&sources, print)),
        Stage::Finding(task) => match task.poll() {
            None => {}
            Some(Ok(Some(bytes))) => {
                info!("The server's map is here already");
                fetch.stage = Stage::Loading(Task::spawn(move || {
                    let loaded = load(&bytes);
                    if loaded.is_err() {
                        // Not to be found again: the server's (if it's the same) may come.
                        forget(&sources, print);
                    }
                    loaded
                }));
            }
            Some(Ok(None) | Err(_)) => {
                fetch.stage = Stage::Downloading {
                    bytes: Vec::with_capacity(fetch.size as usize),
                    asked: 0,
                };
            }
        },
        Stage::Downloading { bytes, .. } if bytes.len() as u32 == fetch.size => {
            let bytes = std::mem::take(bytes);
            fetch.stage = Stage::Loading(Task::spawn(move || {
                if fingerprint(&bytes) != print {
                    return Err(DAMAGED.to_string());
                }
                let loaded = load(&bytes)?;
                keep(&sources, print, &bytes);
                Ok(loaded)
            }));
        }
        Stage::Downloading { .. } => {}
        Stage::Loading(task) => match task.poll() {
            None => {}
            Some(Ok(Ok(loaded))) => {
                commands.queue(move |world: &mut World| switch(world, loaded));
                let hello = ToServer::Hello {
                    protocol: PROTOCOL,
                    map: print,
                    name: connection.name.clone(),
                    password: connection.password.clone(),
                };
                connection.say(&hello);
                return;
            }
            Some(Ok(Err(why)) | Err(why)) => return fail(connection, why),
        },
    }
    // The first pieces, or more as the window grows (otherwise asked as pieces come).
    for index in fetch.next_asks() {
        connection.say(&ToServer::MapPiece { index });
    }
    connection.fetch = Some(fetch);
}

/// Off a server on another map (natively): the built-in map back, read on a thread
/// (`go_home`, in `client::Leave`), put in place once read (`come_home`) unless a server
/// is being joined by then (that join goes its own map's way).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Resource)]
pub(super) struct Homecoming(Task<Option<Result<Loaded, String>>>);

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn go_home(
    mut commands: Commands,
    terrain: Res<Terrain>,
    sources: Option<Res<MapSources>>,
) {
    if !sources
        .map_or_else(MapSources::default, |s| s.clone())
        .built_in
    {
        return;
    }
    // (A streamed map, even of the built-in map, goes too: its groups came for the server
    // left.)
    let (print, streamed) = (terrain.fingerprint, terrain.is_streamed());
    commands.insert_resource(Homecoming(Task::spawn(move || {
        let bytes = Terrain::built_in();
        (streamed || fingerprint(&bytes) != print).then(|| load(&bytes))
    })));
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn come_home(
    mut commands: Commands,
    home: Option<ResMut<Homecoming>>,
    connection: Option<Res<Connection>>,
) {
    let Some(mut home) = home else {
        return;
    };
    let Some(done) = home.0.poll() else {
        return;
    };
    commands.remove_resource::<Homecoming>();
    if connection.is_some() {
        return;
    }
    match done {
        Ok(Some(Ok(loaded))) => commands.queue(move |world: &mut World| switch(world, loaded)),
        Ok(None) => {}
        Ok(Some(Err(why))) | Err(why) => warn!("Back on the built-in map: {why}"),
    }
}

/// The server's map, read, with what's built from it once (a streamed map's has no road
/// network: the traffic lights are its layer's, `traffic::lights::Signalling`).
pub struct Loaded {
    terrain: Terrain,
    network: Option<Network>,
}

impl Loaded {
    /// The map's fingerprint.
    pub(super) fn fingerprint(&self) -> u64 {
        self.terrain.fingerprint
    }

    /// A streamed map from its layer's file (`Terrain::from_layer`), no group here yet:
    /// what a streamed join switches to (`switch`) before its groups come
    /// (`net::map_stream`).
    pub(crate) fn streamed(layer: &[u8]) -> Result<Self, String> {
        let terrain = Terrain::from_layer(layer)
            .map_err(|e| format!("The server's map couldn't be read: {e}"))?;
        Ok(Self {
            terrain,
            network: None,
        })
    }
}

/// Reads a map file and builds what's built from it once: the houses and trees to hit
/// (natively, a thread does this; on the web it holds the page up: measured in the log).
fn load(bytes: &[u8]) -> Result<Loaded, String> {
    let start = Instant::now();
    let mut terrain =
        Terrain::parse(bytes).map_err(|e| format!("The server's map couldn't be read: {e}"))?;
    let parsed = start.elapsed().as_secs_f32();
    terrain.obstacles = crate::obstacles::build(&terrain);
    let built = start.elapsed().as_secs_f32();
    let network = Network::new(&terrain);
    let total = start.elapsed().as_secs_f32();
    info!(
        "The server's map read in {total:.2} s (the file {parsed:.2} s, obstacles {:.2} s, \
         the road network {:.2} s)",
        built - parsed,
        total - built
    );
    Ok(Loaded {
        terrain,
        network: Some(network),
    })
}

/// Puts the world on a map read while joining (before there's a car): the map and its
/// road network, the scenery and the map view built anew, the camera's start on it. Our
/// car (on the map before) goes: the server gives one on this.
pub(super) fn switch(world: &mut World, loaded: Loaded) {
    let Loaded { terrain, network } = loaded;
    info!("On the server's map {:016x} now", terrain.fingerprint);
    world.insert_resource(Spawn::for_map(&terrain));
    world.insert_resource(terrain);
    match network {
        Some(network) => world.insert_resource(network),
        None => {
            world.remove_resource::<Network>();
        }
    }
    if world.contains_resource::<Messages<crate::scenery::Reload>>() {
        world.write_message(crate::scenery::Reload);
    }
    if let Some(mut view) = world.get_resource_mut::<crate::map::MapView>() {
        view.forget_map();
    }
    let cars: Vec<Entity> = (world.query_filtered::<Entity, With<crate::car::Car>>())
        .iter(world)
        .collect();
    for car in cars {
        world.despawn(car);
    }
    if let Some(mut prediction) = world.get_resource_mut::<super::predict::Prediction>() {
        prediction.forget();
    }
}

/// Work done off the main thread (natively a thread of its own; on the web, which has
/// none, the next time it's looked at, or a JavaScript promise), looked at each frame.
pub struct Task<T>(platform::TaskInner<T>);

#[cfg(not(target_arch = "wasm32"))]
use native as platform;
#[cfg(not(target_arch = "wasm32"))]
pub use native::cache;
use platform::{find, forget, keep};
#[cfg(target_arch = "wasm32")]
use web as platform;

/// Natively: the built-in map and a cache folder, and work on threads of its own.
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use bevy::log::warn;

    use super::{MapSources, Task};
    use crate::terrain::{Terrain, fingerprint};

    pub enum TaskInner<T> {
        Thread(Option<std::thread::JoinHandle<T>>),
        Done(Option<Box<T>>),
    }

    impl<T: Send + 'static> Task<T> {
        pub(in crate::net) fn spawn(work: impl FnOnce() -> T + Send + 'static) -> Self {
            let thread = std::thread::Builder::new()
                .name("map".into())
                .spawn(work)
                .expect("couldn't start a thread");
            Self(TaskInner::Thread(Some(thread)))
        }

        /// Done already, with `value`.
        pub(in crate::net) fn done(value: T) -> Self {
            Self(TaskInner::Done(Some(Box::new(value))))
        }

        /// What it came to, once done (an error if it failed).
        pub(in crate::net) fn poll(&mut self) -> Option<Result<T, String>> {
            match &mut self.0 {
                TaskInner::Done(value) => value.take().map(|value| Ok(*value)),
                TaskInner::Thread(thread) => {
                    if !thread.as_ref()?.is_finished() {
                        return None;
                    }
                    let done = thread.take()?.join();
                    Some(done.map_err(|_| "The server's map couldn't be read".to_string()))
                }
            }
        }
    }

    /// The map with `print` if it's here: built in, or cached (checked by its hash).
    pub fn find(sources: &MapSources, print: u64) -> Task<Option<Vec<u8>>> {
        let sources = sources.clone();
        Task::spawn(move || {
            if sources.built_in {
                let bytes = Terrain::built_in();
                if fingerprint(&bytes) == print {
                    return Some(bytes);
                }
            }
            cache::find(sources.cache.as_deref()?, print)
        })
    }

    /// Caches a map that came from the server.
    pub fn keep(sources: &MapSources, print: u64, bytes: &[u8]) {
        if let Some(dir) = &sources.cache
            && let Err(e) = cache::keep(dir, print, bytes)
        {
            warn!("Couldn't cache the server's map: {e}");
        }
    }

    /// Lets go of a cached map that couldn't be read.
    pub fn forget(sources: &MapSources, print: u64) {
        if let Some(dir) = &sources.cache {
            cache::forget(dir, print);
        }
    }

    /// The cache natively: a file per map in a folder, named by the fingerprint.
    pub mod cache {
        use std::path::{Path, PathBuf};
        use std::time::{Duration, SystemTime};

        use bevy::log::warn;

        use super::super::KEPT;
        use crate::terrain::fingerprint;

        /// A `.part` file this old is left over from a game that stopped while writing it.
        const STALE: Duration = Duration::from_secs(600);

        pub fn path(dir: &Path, print: u64) -> PathBuf {
            dir.join(format!("{print:016x}.terrain"))
        }

        /// The cached map with `print`, if there is one and it's whole (one that isn't goes);
        /// it counts as used now.
        pub fn find(dir: &Path, print: u64) -> Option<Vec<u8>> {
            let path = path(dir, print);
            let bytes = std::fs::read(&path).ok()?;
            if fingerprint(&bytes) != print {
                warn!("{} is damaged; deleted", path.display());
                let _ = std::fs::remove_file(&path);
                return None;
            }
            touch(&path);
            Some(bytes)
        }

        /// Caches a map (whole or not at all: written beside it, then renamed), and lets go of
        /// all but the `KEPT` latest used.
        pub fn keep(dir: &Path, print: u64, bytes: &[u8]) -> Result<(), String> {
            let path = path(dir, print);
            let part = path.with_extension("part");
            std::fs::create_dir_all(dir)
                .and_then(|()| std::fs::write(&part, bytes))
                .and_then(|()| std::fs::rename(&part, &path))
                .map_err(|e| format!("{}: {e}", path.display()))?;
            touch(&path);
            prune(dir);
            Ok(())
        }

        /// Deletes the cached map with `print` (one that couldn't be read).
        pub fn forget(dir: &Path, print: u64) {
            let path = path(dir, print);
            if std::fs::remove_file(&path).is_ok() {
                warn!("{} couldn't be read; deleted", path.display());
            }
        }

        fn touch(path: &Path) {
            let file = std::fs::File::options().write(true).open(path);
            let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
        }

        /// Deletes all but the `KEPT` maps used last, and parts left over.
        fn prune(dir: &Path) {
            let mut maps = Vec::new();
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                let modified = entry.metadata().and_then(|m| m.modified()).ok();
                let modified = modified.unwrap_or(SystemTime::UNIX_EPOCH);
                match path.extension().and_then(|e| e.to_str()) {
                    Some("terrain") => maps.push((modified, path)),
                    Some("part") if modified.elapsed().is_ok_and(|age| age > STALE) => {
                        let _ = std::fs::remove_file(&path);
                    }
                    _ => {}
                }
            }
            maps.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
            for (_, path) in maps.into_iter().skip(KEPT) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// The cache on the web: IndexedDB (local storage holds only about 5 MB), a database
/// `car-sim-maps` with the maps by fingerprint (`maps`) and when each was last used
/// (`used`).
#[cfg(target_arch = "wasm32")]
mod web {
    use bevy::log::warn;
    use js_sys::{Promise, Uint8Array};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;

    use super::{KEPT, MapSources, Task};
    use crate::terrain::fingerprint;

    pub type TaskInner<T> = std::sync::Arc<std::sync::Mutex<WebTask<T>>>;

    pub enum WebTask<T> {
        Later(Box<dyn FnOnce() -> T + Send>),
        Waiting,
        Done(T),
        Taken,
    }

    impl<T: Send + 'static> Task<T> {
        /// Done the next time it's looked at (the frame after, so the screen can say what's
        /// going on while it holds the page up).
        pub(in crate::net) fn spawn(work: impl FnOnce() -> T + Send + 'static) -> Self {
            Self(std::sync::Arc::new(std::sync::Mutex::new(WebTask::Later(
                Box::new(work),
            ))))
        }

        /// Done already, with `value`.
        pub(in crate::net) fn done(value: T) -> Self {
            Self(std::sync::Arc::new(std::sync::Mutex::new(WebTask::Done(
                value,
            ))))
        }

        pub(in crate::net) fn from_future(
            future: impl std::future::Future<Output = T> + 'static,
        ) -> Self {
            let task = std::sync::Arc::new(std::sync::Mutex::new(WebTask::Waiting));
            let done = task.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let result = future.await;
                *done.lock().unwrap() = WebTask::Done(result);
            });
            Self(task)
        }

        pub(in crate::net) fn poll(&mut self) -> Option<Result<T, String>> {
            let mut task = self.0.lock().unwrap();
            match std::mem::replace(&mut *task, WebTask::Taken) {
                WebTask::Later(work) => Some(Ok(work())),
                WebTask::Done(result) => Some(Ok(result)),
                waiting => {
                    *task = waiting;
                    None
                }
            }
        }
    }

    #[wasm_bindgen(inline_js = r#"
function open() {
  return new Promise((ok, fail) => {
    const request = indexedDB.open("car-sim-maps", 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("maps");
      request.result.createObjectStore("used");
    };
    request.onsuccess = () => ok(request.result);
    request.onerror = () => fail(request.error);
  });
}
function done(request) {
  return new Promise((ok, fail) => {
    request.onsuccess = () => ok(request.result);
    request.onerror = () => fail(request.error);
  });
}
function finished(transaction) {
  return new Promise((ok, fail) => {
    transaction.oncomplete = () => ok();
    transaction.onerror = transaction.onabort = () => fail(transaction.error);
  });
}
export async function map_cache_find(key) {
  const db = await open();
  try {
    const transaction = db.transaction(["maps", "used"], "readwrite");
    const bytes = await done(transaction.objectStore("maps").get(key));
    if (bytes !== undefined) transaction.objectStore("used").put(Date.now(), key);
    await finished(transaction);
    return bytes === undefined ? null : bytes;
  } finally {
    db.close();
  }
}
export async function map_cache_keep(key, bytes, kept) {
  const db = await open();
  try {
    let transaction = db.transaction(["maps", "used"], "readwrite");
    transaction.objectStore("maps").put(bytes, key);
    transaction.objectStore("used").put(Date.now(), key);
    await finished(transaction);
    transaction = db.transaction(["maps", "used"], "readwrite");
    const used = transaction.objectStore("used");
    const [keys, times] = await Promise.all([done(used.getAllKeys()), done(used.getAll())]);
    const latest = keys.map((k, i) => [times[i], k]).sort((a, b) => b[0] - a[0]);
    for (const [, k] of latest.slice(kept)) {
      transaction.objectStore("maps").delete(k);
      used.delete(k);
    }
    await finished(transaction);
  } finally {
    db.close();
  }
}
export async function map_cache_forget(key) {
  const db = await open();
  try {
    const transaction = db.transaction(["maps", "used"], "readwrite");
    transaction.objectStore("maps").delete(key);
    transaction.objectStore("used").delete(key);
    await finished(transaction);
  } finally {
    db.close();
  }
}
"#)]
    extern "C" {
        fn map_cache_find(key: &str) -> Promise;
        fn map_cache_keep(key: &str, bytes: &Uint8Array, kept: u32) -> Promise;
        fn map_cache_forget(key: &str) -> Promise;
    }

    fn key(print: u64) -> String {
        format!("{print:016x}")
    }

    /// The cached map with `print`, if there is one and it's whole.
    pub fn find(_sources: &MapSources, print: u64) -> Task<Option<Vec<u8>>> {
        Task::from_future(cached(print))
    }

    async fn cached(print: u64) -> Option<Vec<u8>> {
        let found = match JsFuture::from(map_cache_find(&key(print))).await {
            Ok(found) => found,
            Err(e) => {
                warn!("The map cache couldn't be read: {e:?}");
                return None;
            }
        };
        if found.is_null() || found.is_undefined() {
            return None;
        }
        let bytes = Uint8Array::new(&found).to_vec();
        (fingerprint(&bytes) == print).then_some(bytes)
    }

    /// Caches a map, and lets go of all but the `KEPT` latest used (in the background).
    pub fn keep(_sources: &MapSources, print: u64, bytes: &[u8]) {
        let bytes = bytes.to_vec();
        wasm_bindgen_futures::spawn_local(async move {
            let array = Uint8Array::from(&bytes[..]);
            drop(bytes);
            let kept = map_cache_keep(&key(print), &array, KEPT as u32);
            if let Err(e) = JsFuture::from(kept).await {
                warn!("Couldn't cache the server's map: {e:?}");
            }
        });
    }

    /// Lets go of a cached map that couldn't be read (in the background).
    pub fn forget(_sources: &MapSources, print: u64) {
        let forgotten = map_cache_forget(&key(print));
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = JsFuture::from(forgotten).await {
                warn!("Couldn't delete the cached map: {e:?}");
            }
        });
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;

    /// The cache keeps the `KEPT` maps used last, and a damaged one goes.
    #[test]
    fn the_cache_keeps_the_latest_maps() {
        let dir = std::env::temp_dir().join(format!("car-sim-map-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files: Vec<Vec<u8>> = (0..5).map(|i| vec![i; 100]).collect();
        let prints: Vec<u64> = files.iter().map(|file| fingerprint(file)).collect();
        for (i, file) in files.iter().enumerate().take(4) {
            cache::keep(&dir, prints[i], file).unwrap();
            // Used one after the other (a second apart), the first last.
            let used = SystemTime::now() - Duration::from_secs(100 - i as u64);
            let used = if i == 0 { SystemTime::now() } else { used };
            let path = cache::path(&dir, prints[i]);
            let opened = std::fs::File::options().write(true).open(path).unwrap();
            opened.set_modified(used).unwrap();
        }
        cache::keep(&dir, prints[4], &files[4]).unwrap();
        let kept: Vec<bool> = (prints.iter())
            .map(|&print| cache::find(&dir, print).is_some())
            .collect();
        assert_eq!(kept, [true, false, false, true, true]);
        std::fs::write(cache::path(&dir, prints[4]), b"damaged").unwrap();
        assert_eq!(cache::find(&dir, prints[4]), None);
        assert!(!cache::path(&dir, prints[4]).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
