//! Streaming the server's map over HTTP (see "Streaming the map" in
//! `src/editor/CLAUDE.md` and "The server's map" in the net notes): a server with a map
//! URL (`--map-url`) says it in `ToClient::MapIs`; the game fetches the layer
//! (`URL/<fingerprint>-<version>/layer.bin`: `stream::folder`, `stream::LAYER`), switches to it
//! (`map_file::Loaded::streamed`, `map_file::switch`) and says hello again, then fetches
//! the groups round where it's wanted (`stream::group_file`), nearest first, a few at a
//! time (`IN_FLIGHT`), and hands what came to the map in batches
//! (`terrain::stream::Changing`: a few steps a frame on the main thread, `STEP_BUDGET`,
//! on every platform; one batch at a time), evicting those beyond the eviction ring in the
//! same batch. A file that doesn't come, or doesn't read, is logged
//! and asked for again later (`backoff`); nothing here panics.
//!
//! **Where** (`focus`): the car we watch (`Following`), else our car, else where the
//! server's latest state of it is (before it's placed: the join); also round the
//! `Lookouts` (the screenshots'). **The rings**
//! (`Rings`): groups within `LOAD` of it are fetched, those beyond `EVICT` go. **Waiting**:
//! our car isn't placed (`client::take_your_car`) and the prediction holds it
//! (`predict::reconcile`) while the map within `HOLD` of it isn't `Terrain::settled`; the
//! server's state is taken as it comes meanwhile. A far move the server makes (a round's
//! start, the end of a rescue) comes with no warning, so the car holds there until its
//! groups come; the rescue's flight is followed (our car's body follows the server's copy).
//!
//! The fetching itself is a `Source`: HTTP natively (`ureq` on a thread per file), the
//! browser's `fetch` on the web (a promise), a closure in the tests (`MapFiles` puts one
//! in). The rest is the same everywhere, so the native tests cover it.

use crate::maths;
use std::collections::HashMap;
use std::sync::Arc;

use bevy::platform::time::Instant;
use bevy::prelude::*;

use super::client::{Connection, RemoteCar, Status};
use super::map_file::{Loaded, Progress, Task};
use super::predict::Prediction;
use super::protocol::{PROTOCOL, ToServer};
use crate::car::Car;
use crate::physics::collision::Tile;
use crate::scenery::worker::{BoxesMade, Builders, Reply, ToWorker};
use crate::terrain::{Terrain, stream};

/// The load ring (m round the focus, as `Terrain::groups_near`: a square): the view's
/// farthest reach (`ViewDistance::Far`'s, 560 m: a chunk is drawn out to there) plus the
/// chunk round it a chunk's build looks at (96 m), plus some 150 m for the car to go on
/// while the next groups come (a group takes a round trip or two; at 70 m/s a couple of
/// seconds). About 25 groups (Gerach's median group file is 52 KB: some 1.3 MB).
pub const LOAD: f32 = 800.0;
/// The eviction ring (m): a group goes once none of it is within this. More than the load
/// ring by most of a group (384 m), so driving to and fro across a group's side doesn't
/// fetch it again and again; at most about 49 groups here (some 55 MiB with their indices
/// and obstacles).
pub const EVICT: f32 = 1100.0;
/// The car steps only where the map within this is here (m, `Terrain::settled`): more
/// than a frame's or a replay's way (`predict::reconcile` drives up to two seconds again,
/// over ground it drove on), with the car's size.
pub const HOLD: f32 = 50.0;
/// How many files are asked for at once.
pub const IN_FLIGHT: usize = 4;
/// Groups that came are handed to the map at most this often (s; a batch of one costs
/// about 5 ms natively, a few ms more each group more: `Changing`'s steps, spread over
/// frames), at once while our car waits for them, or when nothing more is coming.
pub const BATCH_EVERY: f64 = 1.0;
/// The most groups handed over in one batch while driving, and while our car waits for
/// them.
pub const BATCH: usize = 3;
pub const MOST_BATCH: usize = 16;
/// Groups beyond the eviction ring go with the next batch, or on their own after this
/// long (s).
const EVICT_EVERY: f64 = 5.0;
/// A batch goes into the map a few of its steps (`Changing`) a frame, on the main thread
/// on every platform: they're taken until this much of the frame has gone to them (s), at
/// least one a frame; one going on piece by piece (inflating, a group's obstacles) stops
/// after the piece that passes it.
pub const STEP_BUDGET: f32 = 0.001;
/// After a frame's first step, one that goes all at once (reading a group, putting a list
/// together) is taken only if the longest of its kind so far would end within this (s):
/// so a frame's steps stay within about 2 ms natively (`Stats::stepped`; a step longer
/// than any before of its kind, or the piece that passes `STEP_BUDGET`, a big house's or
/// a long fence's boxes, may pass it).
pub const MOST_STEPPED: f32 = 0.002;
/// While our car waits for the map (held where it isn't here, or not placed yet: it
/// stands still, so a longer frame isn't felt), the steps' budget grows by this each frame
/// (`STEP_BUDGET` times it, again and again), up to `BEHIND_BUDGET`, and goes back to
/// `STEP_BUDGET` once the car drives on: so streaming that fell behind catches up.
const GROWS: f32 = 1.5;
/// The most a frame's steps take while our car waits (s; `MOST_STEPPED` past it likewise).
pub const BEHIND_BUDGET: f32 = 0.008;
/// The map's collision boxes (houses, trees, fences…: `Terrain::obstacles`) are only for
/// our car's prediction here (the server simulates every car, other cars are dead
/// reckoned), so the game keeps them only near our car (user's decision), a group's at a
/// time, made by the chunks' builder (`ToWorker::Boxes`, off the main thread) and put in
/// (`Terrain::put_boxes`). Always those within this of it (m, as `Terrain::groups_near`):
/// more than a replay's way back (`predict::reconcile` drives up to two seconds again)
/// and room to turn.
pub const BOXES_ROUND: f32 = 150.0;
/// And those `Terrain::settled` will want (`Rings::hold` and the things' reach round each
/// point) along its way as far as it goes in this long (s) at its speed, a point every
/// `BOXES_STEP` (m): more than the builder takes to make a group's (its queue's parts and
/// builds before them, then 3–6 ms a motorway group natively, the web about twice), so
/// the car never waits for them driving on.
pub const BOXES_AHEAD: f32 = 4.0;
const BOXES_STEP: f32 = 50.0;
/// Groups' boxes go only once the group is this far off (m) and not wanted ahead: slack,
/// so weaving or braking doesn't make and drop them again and again.
pub const BOXES_KEEP: f32 = 600.0;
/// The first wait before asking again for a file that didn't come (s), doubled each time
/// up to `MOST_RETRY`.
const FIRST_RETRY: f64 = 1.0;
const MOST_RETRY: f64 = 30.0;
/// How often the layer is tried before the join gives up (with why).
const LAYER_TRIES: u32 = 5;
/// The largest file taken (bytes): Gerach's layer is 7.1 MiB, its largest group 324 KB.
#[cfg(not(target_arch = "wasm32"))]
const MOST_FILE: u64 = 256 << 20;

/// The rings round the focus (m; see `LOAD`, `EVICT`, `HOLD`): the game's own unless an
/// app (a test) puts others in.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Rings {
    pub load: f32,
    pub evict: f32,
    pub hold: f32,
}

impl Default for Rings {
    fn default() -> Self {
        Self {
            load: LOAD,
            evict: EVICT,
            hold: HOLD,
        }
    }
}

/// Where the map's files come from: started with a path under the map's URL
/// (`<folder>/<file>`), done some frames later (or at once).
pub trait Source: Send + Sync + 'static {
    fn get(&self, path: &str) -> Task<Result<Vec<u8>, String>>;
}

/// A closure answering at once (the tests' files in memory).
impl<F> Source for F
where
    F: Fn(&str) -> Result<Vec<u8>, String> + Send + Sync + 'static,
{
    fn get(&self, path: &str) -> Task<Result<Vec<u8>, String>> {
        Task::done(self(path))
    }
}

/// Other places the map is wanted round besides the focus (the screenshots' cameras and
/// places; a quick travel's point, `Connection::trip`, is one too): the groups within the
/// load ring of each are fetched after the focus's, and kept as the focus's are.
#[derive(Resource, Clone, Default, Debug)]
pub struct Lookouts(pub Vec<Vec2>);

/// The source of the map's files in place of HTTP from the server's URL (tests).
#[derive(Resource, Clone)]
pub struct MapFiles(pub Arc<dyn Source>);

/// Whether `url` will do for `--map-url`: an `http(s)://` URL or a path on the server's
/// host (from `/`).
pub fn check_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    let absolute = url.starts_with("https://") || url.starts_with("http://");
    if !absolute && !url.starts_with('/') {
        return Err(format!(
            "{url:?}: an http(s):// URL or a path on this server's host (from /)"
        ));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("{url:?}: no spaces"));
    }
    Ok(())
}

/// The map's URL as the server said it (`MapIs`), on its own: absolute as it is, a path
/// after `origin` (the server's host over HTTPS natively, the page's origin on the web;
/// `Connection::origin`). No `/` at the end.
pub fn resolve(said: &str, origin: &str) -> String {
    let said = said.trim().trim_end_matches('/');
    if said.contains("://") {
        said.to_string()
    } else {
        let origin = origin.trim_end_matches('/');
        let path = said.trim_start_matches('/');
        format!("{origin}/{path}")
    }
}

/// Where a path the server gives (`--map-url /map`) is on the server joined at
/// `address` (`net::url`): HTTPS on its host (not its game port); on the web, the
/// page's origin.
pub fn origin(address: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = address;
        web_sys::window()
            .and_then(|window| window.location().origin().ok())
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let url = super::url(address);
        match url.rsplit_once(':') {
            Some((host, port)) if port.parse::<u16>().is_ok() && host != "https" => {
                host.to_string()
            }
            _ => url,
        }
    }
}

/// The files over HTTP from `base` (`resolve`'s).
pub fn http(base: &str) -> Arc<dyn Source> {
    Arc::new(Http::new(base))
}

/// The map's files over HTTP: natively blocking on a thread per file (`ureq`), on the web
/// the browser's `fetch`.
struct Http {
    base: String,
    #[cfg(not(target_arch = "wasm32"))]
    agent: ureq::Agent,
}

impl Http {
    fn new(base: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            #[cfg(not(target_arch = "wasm32"))]
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(60)))
                .user_agent("car-sim")
                .build()
                .into(),
        }
    }
}

impl Source for Http {
    fn get(&self, path: &str) -> Task<Result<Vec<u8>, String>> {
        let url = format!("{}/{path}", self.base);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let agent = self.agent.clone();
            Task::spawn(move || {
                let mut response = agent.get(&url).call().map_err(|e| format!("{url}: {e}"))?;
                (response.body_mut().with_config().limit(MOST_FILE))
                    .read_to_vec()
                    .map_err(|e| format!("{url}: {e}"))
            })
        }
        #[cfg(target_arch = "wasm32")]
        {
            Task::from_future(web::fetch(url))
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use js_sys::Uint8Array;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    /// `url`'s bytes, through the browser's `fetch`.
    pub async fn fetch(url: String) -> Result<Vec<u8>, String> {
        let window = web_sys::window().ok_or("no window")?;
        let response = JsFuture::from(window.fetch_with_str(&url))
            .await
            .map_err(|e| format!("{url}: {e:?}"))?;
        let response: web_sys::Response =
            (response.dyn_into()).map_err(|_| format!("{url}: not a response"))?;
        if !response.ok() {
            return Err(format!("{url}: HTTP {}", response.status()));
        }
        let buffer = (response.array_buffer()).map_err(|e| format!("{url}: {e:?}"))?;
        let buffer = (JsFuture::from(buffer).await).map_err(|e| format!("{url}: {e:?}"))?;
        Ok(Uint8Array::new(&buffer).to_vec())
    }
}

/// The server's map coming over HTTP, from `MapIs` on (in `Connection::stream`).
pub struct Stream {
    fingerprint: u64,
    /// The map's URL, `resolve`d.
    base: String,
    source: Option<Arc<dyn Source>>,
    stage: Stage,
    /// Groups asked for, not come yet.
    asked: HashMap<UVec2, Task<Result<Vec<u8>, String>>>,
    /// Groups come, not handed to the map yet; whether each is to go on its own (a batch
    /// it was in was damaged: which one is found so).
    came: Vec<(UVec2, Vec<u8>, bool)>,
    /// Groups that didn't come or read: how often, and not before when to ask again (s).
    failed: HashMap<UVec2, (u32, f64)>,
    /// The batch being put together (one at a time), and the longest step of each kind
    /// so far (s, `Stepping::steps`).
    changing: Option<Change>,
    step_costs: HashMap<&'static str, f32>,
    /// The frame's steps' budget (s): `STEP_BUDGET`, more while our car waits (`GROWS`).
    budget: f32,
    /// When the last batch went to the map (s).
    batched: f64,
    /// Whether our car waits for the map (not placed yet, or held), and how many of the
    /// groups it needs are here, of how many (`Progress::Ground`).
    waiting: Option<(u32, u32)>,
    /// Groups whose collision boxes were asked of the builder, and when.
    boxes_asked: HashMap<UVec2, Instant>,
    pub(super) stats: Stats,
    /// What `groups` and `keep_boxes` work with every frame, kept (their room reused).
    scratch: Scratch,
    /// Finding our car (kept: a query made each frame allocates).
    cars: Option<QueryState<&'static Car>>,
}

/// The lists `Stream::groups` and `Stream::keep_boxes` fill every frame, kept from frame
/// to frame.
#[derive(Default)]
struct Scratch {
    lookouts: Vec<Vec2>,
    wanted: Vec<UVec2>,
    near: Vec<UVec2>,
    needed: Vec<UVec2>,
    keep: Vec<UVec2>,
    missing: Vec<UVec2>,
    evict: Vec<UVec2>,
    want: Vec<UVec2>,
    settle: Vec<UVec2>,
    ask: Vec<UVec2>,
    drop: Vec<UVec2>,
}

/// What streaming cost so far (for the log and the tests).
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Bytes fetched (the layer's too), groups fetched and evicted.
    pub bytes: usize,
    pub groups: usize,
    pub evicted: usize,
    /// Files that didn't come or read.
    pub failures: usize,
    /// Batches handed to the map; the longest and all of them on the frame (s: put in
    /// place, the parked cars put back), all of their work (s: their steps over frames),
    /// the longest frame's steps, and how many frames' steps took over `MOST_STEPPED` of
    /// how many frames took steps (all while our car drove: within `STEP_BUDGET`), and
    /// the longest frame's steps while it waited (`BEHIND_BUDGET`).
    pub batches: usize,
    pub longest: f32,
    pub total: f32,
    pub work: f32,
    pub stepped: f32,
    pub over: (usize, usize),
    pub behind: f32,
    /// Bytes handed to the map (the layer's and the groups').
    pub handed: usize,
    /// Bytes and groups handed to the map when our car was first placed (the join's cost).
    pub placed: Option<(usize, usize)>,
    /// Groups' collision boxes put in (made by the builder) and dropped, the most groups
    /// with boxes at once, the longest wait for them (s, asked to put in) and the longest
    /// frame's putting in (s).
    pub boxes_made: usize,
    pub boxes_dropped: usize,
    pub boxed: usize,
    pub boxes_wait: f32,
    pub boxes_put: f32,
}

/// A batch's groups going into a copy of the map a few steps a frame, and the map's
/// revision it was copied at.
struct Change {
    work: Box<Stepping>,
    revision: u64,
    groups: Vec<UVec2>,
}

/// A batch going into the copy `copy` step by step.
struct Stepping {
    copy: Option<Terrain>,
    changing: stream::Changing,
    batch: Vec<(UVec2, Vec<u8>, bool)>,
    evict: Vec<UVec2>,
    /// Its steps' time so far (s).
    took: f32,
    /// What they came to, once done (put in place the frame after).
    done: Option<Changed>,
}

impl Stepping {
    /// Its steps within `budget` (s; `STEP_BUDGET`, or more while behind; at least one):
    /// done or not, and how long they took (s). After the first, one that goes all at once
    /// is taken only if it's likely to end within `MOST_STEPPED` past the budget's
    /// `STEP_BUDGET` (by the longest of its kind so far, `longest`); one that goes on
    /// piece by piece stops where the budget ends.
    fn steps(
        &mut self,
        longest: &mut HashMap<&'static str, f32>,
        budget: f32,
    ) -> (Option<Changed>, f32) {
        let most = MOST_STEPPED + budget - STEP_BUDGET;
        let start = Instant::now();
        let files: Vec<&[u8]> = (self.batch.iter())
            .map(|(_, bytes, _)| bytes.as_slice())
            .collect();
        let mut first = true;
        loop {
            let copy = self.copy.as_mut().expect("not done yet");
            let (kind, piecewise) = self.changing.next_step();
            let before = start.elapsed().as_secs_f32();
            let likely = longest.get(kind).copied().unwrap_or(0.0);
            if !first && !piecewise && before + likely > most {
                self.took += before;
                return (None, before);
            }
            first = false;
            let done = (self.changing).step_within(copy, &files, budget - before);
            let took = start.elapsed().as_secs_f32();
            if !piecewise {
                let most = longest.entry(kind).or_default();
                *most = most.max(took - before);
            }
            if let Some(done) = done {
                self.took += took;
                let copy = self.copy.take().expect("not done yet");
                let changed = (
                    done.map(|_| copy),
                    std::mem::take(&mut self.batch),
                    std::mem::take(&mut self.evict),
                    self.took,
                );
                return (Some(changed), took);
            }
            if took >= budget {
                self.took += took;
                return (None, took);
            }
        }
    }
}

/// A batch done: the copy changed (or why not), the batch (group, file, alone), the
/// groups evicted, and how long it took (s).
type Changed = (
    Result<Terrain, String>,
    Vec<(UVec2, Vec<u8>, bool)>,
    Vec<UVec2>,
    f32,
);

enum Stage {
    /// Getting the layer: the request (none while waiting to ask again), how often it
    /// failed, and not before when to ask (s).
    Layer {
        asked: Option<Task<Result<Vec<u8>, String>>>,
        tries: u32,
        retry: f64,
    },
    /// Reading it (natively on a thread; the chunks' builder reads it too, `Builders`).
    Reading {
        task: Task<Result<Loaded, String>>,
        tries: u32,
    },
    /// On it: the groups come and go.
    Groups,
}

/// How long to wait after a file failed `tries` times (s).
fn backoff(tries: u32) -> f64 {
    (FIRST_RETRY * maths::powi(2f64, tries.saturating_sub(1).min(16) as i32)).min(MOST_RETRY)
}

impl Stream {
    /// Told by `MapIs`: the map `fingerprint`, its files at `url` (as said; `origin` for a
    /// path).
    pub(super) fn new(fingerprint: u64, url: &str, origin: &str) -> Self {
        Self {
            fingerprint,
            base: resolve(url, origin),
            source: None,
            stage: Stage::Layer {
                asked: None,
                tries: 0,
                retry: f64::NEG_INFINITY,
            },
            asked: HashMap::new(),
            came: Vec::new(),
            failed: HashMap::new(),
            changing: None,
            step_costs: HashMap::new(),
            budget: STEP_BUDGET,
            batched: f64::NEG_INFINITY,
            waiting: None,
            boxes_asked: HashMap::new(),
            stats: Stats::default(),
            scratch: Scratch::default(),
            cars: None,
        }
    }

    /// How far it is, while the join (or our car) waits for it.
    pub fn progress(&self) -> Option<Progress> {
        match &self.stage {
            Stage::Layer { .. } => Some(Progress::Finding),
            Stage::Reading { .. } => Some(Progress::Loading),
            Stage::Groups => (self.waiting).map(|(here, wanted)| Progress::Ground { here, wanted }),
        }
    }

    /// Whether the game is still on its way onto the map (the layer not switched to yet):
    /// it says it's still here meanwhile.
    pub(super) fn joining(&self) -> bool {
        !matches!(self.stage, Stage::Groups)
    }

    fn path(&self, file: &str) -> String {
        format!("{}/{file}", stream::folder(self.fingerprint))
    }
}

/// The server's map is at `url` (`ToClient::MapIs`): fetched from there from now on.
pub(super) fn told(connection: &mut Connection, fingerprint: u64, url: &str) {
    if connection.status != Status::Joining || connection.stream.is_some() {
        return;
    }
    let stream = Stream::new(fingerprint, url, &connection.origin);
    info!(
        "The server's map is {fingerprint:016x}, fetched from {}",
        stream.base
    );
    connection.stream = Some(stream);
}

/// Moves the map's streaming on (an exclusive system in the client's chain, after
/// `receive`): the layer, then the groups round the focus.
pub(super) fn stream_map(world: &mut World) {
    let Some(mut stream) =
        (world.get_resource_mut::<Connection>()).and_then(|mut c| c.stream.take())
    else {
        return;
    };
    if stream.source.is_none() {
        stream.source = Some(match world.get_resource::<MapFiles>() {
            Some(files) => files.0.clone(),
            None => http(&stream.base),
        });
    }
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let keep = match stream.stage {
        Stage::Groups => {
            stream.groups(world, now);
            true
        }
        _ => stream.layer(world, now),
    };
    if keep && let Some(mut connection) = world.get_resource_mut::<Connection>() {
        connection.stream = Some(stream);
    }
}

impl Stream {
    /// Gets the layer, reads it, switches to it and says hello again. False: given up
    /// (the join ends with why).
    fn layer(&mut self, world: &mut World, now: f64) -> bool {
        let source = self.source.clone().expect("a source");
        let layer = self.path(stream::LAYER);
        let failed = |why: String, tries: u32| -> Stage {
            warn!("The map's layer: {why}; again in {:.0} s", backoff(tries));
            Stage::Layer {
                asked: None,
                tries,
                retry: now + backoff(tries),
            }
        };
        match &mut self.stage {
            Stage::Layer {
                asked: asked @ None,
                tries,
                retry,
            } => {
                if *tries >= LAYER_TRIES {
                    let why = "The server's map couldn't be fetched. Try joining again.";
                    give_up(world, why.to_string());
                    return false;
                }
                if now >= *retry {
                    *asked = Some(source.get(&layer));
                }
            }
            Stage::Layer {
                asked: Some(task),
                tries,
                ..
            } => match task.poll() {
                None => {}
                Some(Ok(Ok(bytes))) => {
                    self.stats.bytes += bytes.len();
                    let print = self.fingerprint;
                    let tries = *tries;
                    // The chunks' builder reads it meanwhile (on the web the Worker, while
                    // the main thread does: the join waits for both). It drops the map
                    // before; what it builds of that until the switch is dropped with the
                    // switch's generation (`ToWorker::Clear`). A layer that doesn't read
                    // here is fetched and told it again, or the join ends.
                    if let Some(builders) = world.get_resource::<Builders>() {
                        builders.tell_written(ToWorker::write_layer(&bytes));
                    }
                    let task = Task::spawn(move || {
                        let start = Instant::now();
                        let loaded = Loaded::streamed(&bytes)?;
                        if loaded.fingerprint() != print {
                            return Err("The map's layer is another map's".to_string());
                        }
                        info!(
                            "The map's layer ({} bytes) read in {:.2} s",
                            bytes.len(),
                            start.elapsed().as_secs_f32()
                        );
                        Ok(loaded)
                    });
                    self.stage = Stage::Reading { task, tries };
                }
                Some(Ok(Err(why)) | Err(why)) => {
                    self.stats.failures += 1;
                    self.stage = failed(why, *tries + 1);
                }
            },
            Stage::Reading { task, tries } => match task.poll() {
                None => {}
                Some(Ok(Ok(loaded))) => {
                    super::map_file::switch(world, loaded);
                    self.stats.handed = self.stats.bytes;
                    self.stage = Stage::Groups;
                    let mut connection = world.resource_mut::<Connection>();
                    let hello = ToServer::Hello {
                        protocol: PROTOCOL,
                        map: self.fingerprint,
                        name: connection.name.clone(),
                        password: connection.password.clone(),
                    };
                    connection.say(&hello);
                }
                Some(Ok(Err(why)) | Err(why)) => {
                    self.stats.failures += 1;
                    self.stage = failed(why, *tries + 1);
                }
            },
            Stage::Groups => {}
        }
        true
    }

    /// The groups round the focus: what came handed over, more asked for, those far off
    /// evicted.
    fn groups(&mut self, world: &mut World, now: f64) {
        let rings = world.get_resource::<Rings>().copied().unwrap_or_default();
        let source = self.source.clone().expect("a source");
        // What came.
        let mut failures = Vec::new();
        self.asked.retain(|&g, task| match task.poll() {
            None => true,
            Some(Ok(Ok(bytes))) => {
                self.stats.bytes += bytes.len();
                self.came.push((g, bytes, false));
                false
            }
            Some(Ok(Err(why)) | Err(why)) => {
                failures.push((g, why));
                false
            }
        });
        for (g, why) in failures {
            self.failed(g, &why, now);
        }
        if let Some(change) = &mut self.changing {
            let stepping = &mut change.work;
            let done = match stepping.done.take() {
                Some(done) => Some(done),
                None => {
                    // (What they came to is put in place the frame after.)
                    // (While our car waited the frame before, the budget grows.)
                    self.budget = match self.waiting {
                        Some(_) => (self.budget * GROWS).min(BEHIND_BUDGET),
                        None => STEP_BUDGET,
                    };
                    let (came, took) = stepping.steps(&mut self.step_costs, self.budget);
                    stepping.done = came;
                    if self.budget > STEP_BUDGET {
                        self.stats.behind = self.stats.behind.max(took);
                    } else {
                        self.stats.stepped = self.stats.stepped.max(took);
                        self.stats.over.0 += usize::from(took > MOST_STEPPED);
                        self.stats.over.1 += 1;
                    }
                    None
                }
            };
            if let Some(done) = done {
                let revision = change.revision;
                self.changing = None;
                self.changed(world, done, revision, now);
            }
        }
        let terrain = world.resource::<Terrain>();
        if !terrain.is_streamed() || terrain.fingerprint != self.fingerprint {
            return;
        }
        let mut scratch = std::mem::take(&mut self.scratch);
        self.around(world, now, rings, &source, &mut scratch);
        self.scratch = scratch;
    }

    /// `groups`' part round the focus, with the lists in `s`.
    fn around(
        &mut self,
        world: &mut World,
        now: f64,
        rings: Rings,
        source: &Arc<dyn Source>,
        s: &mut Scratch,
    ) {
        let cars = self.cars.get_or_insert_with(|| world.query::<&Car>());
        let ours =
            (cars.iter(world).next()).map(|car| (car.body.position.xz(), car.body.velocity.xz()));
        let car = ours.map(|(position, _)| position);
        if self.stats.placed.is_none() && car.is_some() {
            self.stats.placed = Some((self.stats.handed, self.stats.groups));
        }
        let holding = world.resource::<Prediction>().holding();
        // On a quick travel, round the nearer end, not under the flight (nothing's fetched
        // or dropped along the way; the far end is a lookout).
        let trip = {
            let connection = world.resource::<Connection>();
            connection.trip.zip(connection.trip_from)
        };
        let flown = trip.zip(car).map(|((to, from), at)| {
            if at.distance(from) < at.distance(to) {
                from
            } else {
                to
            }
        });
        let car = flown.or(car);
        let Some(focus) = focus(world, car) else {
            self.waiting = Some((0, 0));
            return;
        };
        s.lookouts.clear();
        if let Some(lookouts) = world.get_resource::<Lookouts>() {
            s.lookouts.extend_from_slice(&lookouts.0);
        }
        // (Where quick travel flies our car, ahead of it.)
        s.lookouts.extend(world.resource::<Connection>().trip);
        s.lookouts.extend(trip.map(|(_, from)| from));
        let velocity = match flown {
            Some(_) => Vec2::ZERO,
            None => ours.map_or(Vec2::ZERO, |(_, velocity)| velocity),
        };
        self.keep_boxes(world, (focus, velocity), rings, s);
        let Scratch {
            lookouts,
            wanted,
            near,
            needed,
            keep,
            missing,
            evict,
            ..
        } = s;
        let terrain = world.resource::<Terrain>();
        // Nearest first.
        let distance = |g: UVec2| {
            let (lo, hi) = terrain.group_bounds(g);
            focus.clamp(lo, hi).distance(focus)
        };
        terrain.groups_near_into(focus, rings.load, wanted);
        wanted.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)));
        // Then round the lookouts, each nearest first.
        for &at in lookouts.iter() {
            terrain.groups_near_into(at, rings.load, near);
            let from = |g: UVec2| {
                let (lo, hi) = terrain.group_bounds(g);
                at.clamp(lo, hi).distance(at)
            };
            near.sort_by(|a, b| from(*a).total_cmp(&from(*b)));
            for &g in near.iter() {
                if !wanted.contains(&g) {
                    wanted.push(g);
                }
            }
        }
        terrain.groups_to_settle_into(focus, rings.hold, needed);
        let here = needed.iter().filter(|&&g| terrain.group_here(g)).count() as u32;
        let waiting = car.is_none() || holding;
        self.waiting = waiting.then_some((here, needed.len() as u32));
        // Late ones no longer wanted go (they'd only be evicted again).
        terrain.groups_near_into(focus, rings.evict, keep);
        for &at in lookouts.iter() {
            terrain.groups_near_into(at, rings.evict, near);
            keep.extend_from_slice(near);
        }
        self.came.retain(|(g, ..)| keep.contains(g));
        // Asked for: the nearest not here, nor coming, nor waiting to be asked again.
        missing.clear();
        missing.extend((wanted.iter().copied()).filter(|&g| {
            !terrain.group_here(g)
                && !self.asked.contains_key(&g)
                && !self.came.iter().any(|(c, ..)| *c == g)
                && !(self.changing.as_ref()).is_some_and(|c| c.groups.contains(&g))
                && self.failed.get(&g).is_none_or(|&(_, retry)| now >= retry)
        }));
        for &g in missing.iter() {
            if self.asked.len() >= IN_FLIGHT {
                break;
            }
            let task = source.get(&self.path(&stream::group_file(g)));
            self.asked.insert(g, task);
        }
        // Handed over: at once while our car waits (if what came is what it needs, or
        // nothing more is coming), else every so often; those far off go with them, or on
        // their own every so often.
        evict.clear();
        evict.extend(terrain.each_group_here().filter(|g| !keep.contains(g)));
        let quiet = self.asked.is_empty();
        let needed_came = needed
            .iter()
            .any(|g| self.came.iter().any(|(c, ..)| c == g));
        let due = (waiting && (needed_came || quiet)) || quiet || now - self.batched >= BATCH_EVERY;
        let due = if self.came.is_empty() {
            !evict.is_empty() && now - self.batched >= EVICT_EVERY
        } else {
            due
        };
        if !due || self.changing.is_some() {
            return;
        }
        // A suspect alone, else the nearest few (all of them while our car waits).
        self.came
            .sort_by(|a, b| distance(a.0).total_cmp(&distance(b.0)));
        let most = if waiting { MOST_BATCH } else { BATCH };
        let batch: Vec<(UVec2, Vec<u8>, bool)> = match self.came.iter().position(|c| c.2) {
            Some(i) => vec![self.came.remove(i)],
            None => {
                let n = self.came.len().min(most);
                self.came.drain(..n).collect()
            }
        };
        // On a copy of the map (a cheap clone: its lists are shared), a few steps a frame;
        // put in place once done (`changed`).
        let copy = terrain.clone();
        let revision = copy.revision();
        self.batched = now;
        let groups = batch.iter().map(|(g, ..)| *g).collect();
        let work = Box::new(Stepping {
            copy: Some(copy),
            changing: stream::Changing::elsewhere(evict),
            batch,
            evict: evict.clone(),
            took: 0.0,
            done: None,
        });
        self.changing = Some(Change {
            groups,
            work,
            revision,
        });
    }

    /// A batch done (`groups`): the map changed put in place, unless the world's map
    /// changed meanwhile (then its groups are handed over again).
    fn changed(&mut self, world: &mut World, done: Changed, revision: u64, now: f64) {
        let (result, batch, evict, took) = done;
        let terrain = world.resource::<Terrain>();
        if terrain.fingerprint != self.fingerprint || terrain.revision() != revision {
            self.came.extend(batch);
            return;
        }
        match result {
            Ok(mut changed) => {
                let start = Instant::now();
                // (The collision boxes are the world's map's: put in and dropped while
                // the batch went in.)
                changed.keep_boxes_of(world.resource::<Terrain>());
                if let Err(why) = stream::put_changed(world, changed) {
                    warn!("The map's parked cars: {why}");
                }
                // The Worker's map the same (it builds the chunk meshes).
                if let Some(builders) = world.get_resource::<Builders>() {
                    let revision = world.resource::<Terrain>().revision();
                    let files = batch.iter().map(|(_, bytes, _)| bytes.as_slice());
                    builders.tell_written(ToWorker::write_groups(revision, files, &evict));
                }
                let hitch = start.elapsed().as_secs_f32();
                let stats = &mut self.stats;
                stats.batches += 1;
                stats.longest = stats.longest.max(hitch);
                stats.total += hitch;
                stats.work += took;
                stats.groups += batch.len();
                stats.evicted += evict.len();
                for (g, bytes, _) in &batch {
                    self.failed.remove(g);
                    stats.handed += bytes.len();
                }
                debug!(
                    "The map: {} groups came, {} went ({:.0} ms, {:.1} ms on the frame)",
                    batch.len(),
                    evict.len(),
                    took * 1e3,
                    hitch * 1e3
                );
            }
            Err(why) if batch.len() == 1 => {
                let g = batch[0].0;
                self.failed(g, &format!("damaged: {why}"), now);
            }
            Err(_) => {
                // Which one: each on its own.
                self.came
                    .extend(batch.into_iter().map(|(g, bytes, _)| (g, bytes, true)));
            }
        }
    }

    /// The map's collision boxes near our car (`BOXES_ROUND`, what `settled` will want
    /// `BOXES_AHEAD` along its `velocity` from `focus`) and round where it's to be placed or held (the server's
    /// state of it, the lookouts: `Terrain::settled` asks for them): what the builder made
    /// put in, those missing asked of it, those far off dropped (`BOXES_KEEP`). Without a
    /// builder (the web without a Worker) they're made here.
    fn keep_boxes(
        &mut self,
        world: &mut World,
        (focus, velocity): (Vec2, Vec2),
        rings: Rings,
        s: &mut Scratch,
    ) {
        let Scratch {
            lookouts,
            want,
            settle,
            ask,
            drop,
            ..
        } = s;
        let start = Instant::now();
        let builders = world.get_resource::<Builders>().cloned();
        let mut changed = false;
        // What the builder made.
        while let Some(bytes) = builders.as_ref().and_then(|b| b.reply(Reply::Boxes)) {
            let (revision, made, missed) = match BoxesMade::read(&bytes) {
                Ok(Some(BoxesMade {
                    revision,
                    made,
                    missed,
                })) => (revision, made, missed),
                Ok(None) => continue,
                Err(why) => {
                    warn!("The collision boxes the builder made: {why}");
                    continue;
                }
            };
            let mut terrain = world.resource_mut::<Terrain>();
            // (Only our car's physics reads them: what follows the map's changes
            // needn't see this.)
            let terrain = terrain.bypass_change_detection();
            for (g, partial, parts) in made {
                if let Some(asked) = self.boxes_asked.remove(&g) {
                    let waited = asked.elapsed().as_secs_f32();
                    self.stats.boxes_wait = self.stats.boxes_wait.max(waited);
                }
                match Tile::from_parts(parts) {
                    Ok(tile) => {
                        if terrain.put_boxes(g, Arc::new(tile), partial, revision) {
                            self.stats.boxes_made += 1;
                            changed = true;
                        }
                    }
                    Err(why) => warn!("The collision boxes of group {g}: {why}"),
                }
            }
            for g in missed {
                self.boxes_asked.remove(&g);
            }
        }
        // Those wanted: near our car and ahead, and where it's to be placed or held.
        let terrain = world.resource::<Terrain>();
        terrain.groups_near_into(focus, BOXES_ROUND, want);
        let ahead = velocity * BOXES_AHEAD;
        let steps = (ahead.length() / BOXES_STEP).ceil() as usize;
        for k in 1..=steps {
            let at = focus + ahead * k as f32 / steps as f32;
            terrain.groups_to_settle_into(at, rings.hold, settle);
            want.extend_from_slice(settle);
        }
        let told = world.resource::<Prediction>().told_at().map(|p| p.xz());
        for at in std::iter::once(focus)
            .chain(told)
            .chain(lookouts.iter().copied())
        {
            terrain.groups_to_settle_into(at, rings.hold, settle);
            want.extend_from_slice(settle);
        }
        let distance = |g: UVec2| {
            let (lo, hi) = terrain.group_bounds(g);
            focus.clamp(lo, hi).distance(focus)
        };
        want.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)));
        want.dedup();
        ask.clear();
        ask.extend((want.iter().copied()).filter(|&g| {
            terrain.group_here(g) && !terrain.boxes_current(g) && !self.boxes_asked.contains_key(&g)
        }));
        // Those far off and not wanted.
        let far = |g: UVec2, from: Vec2| {
            let (lo, hi) = terrain.group_bounds(g);
            from.clamp(lo, hi).distance(from) > BOXES_KEEP
        };
        drop.clear();
        drop.extend(terrain.each_group_boxed().filter(|&g| {
            !want.contains(&g) && far(g, focus) && lookouts.iter().all(|&at| far(g, at))
        }));
        let revision = terrain.revision();
        let mut terrain = world.resource_mut::<Terrain>();
        let terrain = terrain.bypass_change_detection();
        for &g in drop.iter() {
            changed |= terrain.drop_boxes(g);
            self.stats.boxes_dropped += 1;
        }
        if !ask.is_empty() {
            match &builders {
                Some(builders) => {
                    for &g in ask.iter() {
                        self.boxes_asked.insert(g, start);
                    }
                    builders.tell(&ToWorker::Boxes {
                        revision,
                        groups: ask.clone(),
                    });
                }
                None => {
                    for &g in ask.iter() {
                        if let Some((tile, partial)) = terrain.group_boxes(g) {
                            terrain.put_boxes(g, Arc::new(tile), partial, revision);
                            self.stats.boxes_made += 1;
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            terrain.gather_obstacles();
        }
        self.stats.boxed = self.stats.boxed.max(terrain.each_group_boxed().count());
        self.stats.boxes_put = self.stats.boxes_put.max(start.elapsed().as_secs_f32());
    }

    /// Group `g` didn't come or read (`why`): asked for again later.
    fn failed(&mut self, g: UVec2, why: &str, now: f64) {
        self.stats.failures += 1;
        let (tries, retry) = self.failed.entry(g).or_insert((0, now));
        *tries += 1;
        *retry = now + backoff(*tries);
        warn!(
            "The map's group {} {}: {why}; again in {:.0} s",
            g.x,
            g.y,
            backoff(*tries)
        );
    }
}

/// Where the map is wanted round: the car we watch, else our car (`car`), else where the
/// server's latest state of it is.
fn focus(world: &mut World, car: Option<Vec2>) -> Option<Vec2> {
    let watched = world
        .resource::<Connection>()
        .following
        .as_ref()
        .map(|f| f.car);
    if let Some(id) = watched {
        let mut cars = world.query::<&RemoteCar>();
        let at = (cars.iter(world))
            .find(|car| car.id == id)
            .and_then(|car| car.latest())
            .map(|state| state.position.xz());
        if at.is_some() {
            return at;
        }
    }
    car.or_else(|| world.resource::<Prediction>().told_at().map(|p| p.xz()))
}

/// Ends the join: `why`.
fn give_up(world: &mut World, why: String) {
    warn!("{why}");
    if let Some(mut connection) = world.get_resource_mut::<Connection>() {
        connection.status = Status::Lost(why);
        connection.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_urls_resolve_against_the_servers_host() {
        assert_eq!(
            resolve("/map/", "https://cars.example.org"),
            "https://cars.example.org/map"
        );
        assert_eq!(
            resolve("map", "https://cars.example.org/"),
            "https://cars.example.org/map"
        );
        assert_eq!(
            resolve("https://cdn.example.org/m/", "https://x"),
            "https://cdn.example.org/m"
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            assert_eq!(origin("cars.example.org"), "https://cars.example.org");
            assert_eq!(origin("cars.example.org:5000"), "https://cars.example.org");
            assert_eq!(origin("https://[::1]:4433/"), "https://[::1]");
        }
        assert!(check_url("/map").is_ok() && check_url("https://cdn.example.org/m").is_ok());
        assert!(check_url("map").is_err() && check_url("/a map").is_err());
        assert_eq!(backoff(1), FIRST_RETRY);
        assert_eq!(backoff(3), 4.0 * FIRST_RETRY);
        assert_eq!(backoff(40), MOST_RETRY);
    }
}
