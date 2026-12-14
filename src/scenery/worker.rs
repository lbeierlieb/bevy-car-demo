//! The web's Worker building chunk meshes off the main thread (see "The map's chunks" in
//! the `visuals` skill): the same wasm module started a second time in a Web Worker
//! (`web/worker.js`, given the compiled module by `web/index.html`), with no Bevy app,
//! only a `Builder`. The main thread hands it the map as it streams it (`ToWorker::Layer`,
//! `ToWorker::Groups`: the same files, into a map of its own drawn from only,
//! `Terrain::drawn_only`, and its own `Parts`) and asks for chunks (`ToWorker::Build`,
//! the camera's place and the graphics options with each); it hands back each chunk's
//! meshes as one transferred buffer (`FromWorker::Built`, `arrays`), which the main thread
//! spawns as a chunk built on its own pool would be (`scenery::stream`).
//!
//! The fetching stays on the main thread (`net::map_stream`): where the map is wanted
//! (the car, a watched one, the prediction holding) is the main thread's to know, and a
//! fetch costs it nothing but the bytes, which it needs anyway for the physics.
//!
//! What's platform-free here (the messages, `Builder`) runs natively in the tests, a
//! `Builder` in place of the Worker (`Remote`); only the JavaScript glue is the web's.

// (Natively only the tests have a Worker: `InPlace`.)
#![cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]

use std::collections::VecDeque;
use std::sync::Arc;

use bevy::prelude::*;

use super::arrays::{Reader, Writer, read_built, write_built};
use super::{Built, Options, Outlines, Parts, build_chunk};
use crate::terrain::Terrain;

/// What the main thread tells the Worker.
#[derive(Debug, PartialEq)]
pub(crate) enum ToWorker {
    /// The streamed map's layer (`stream::LAYER`): a map of its own from it, everything
    /// before it dropped.
    Layer(Vec<u8>),
    /// The groups that came (their files) and went, which made the main thread's map
    /// `revision`.
    Groups {
        revision: u64,
        files: Vec<Vec<u8>>,
        evict: Vec<UVec2>,
    },
    /// Build chunk `index` with `options` for the main thread's map at `revision`, the
    /// camera at `eye` keeping the crops' outlines within `unload` of it.
    Build {
        generation: u32,
        revision: u64,
        index: u32,
        detailed: bool,
        crops: bool,
        eye: Vec2,
        unload: f32,
    },
    /// Every build asked for before `generation` dropped (the graphics changed, the map
    /// was switched).
    Clear { generation: u32 },
}

/// What the Worker hands back.
pub(super) enum FromWorker {
    /// Chunk `index` built, as asked by `generation` at `revision` (`missed`: it needed a
    /// chunk that isn't here, or a part of it isn't known yet).
    Built {
        generation: u32,
        revision: u64,
        index: u32,
        built: Built,
    },
    /// Something went wrong (logged).
    Problem(String),
}

impl ToWorker {
    pub(crate) fn write(&self) -> Vec<u8> {
        let mut out = Writer::default();
        match self {
            ToWorker::Layer(bytes) => {
                out.u8(1);
                out.bytes(bytes);
            }
            ToWorker::Groups {
                revision,
                files,
                evict,
            } => {
                out.u8(2);
                out.u64(*revision);
                out.u32(files.len() as u32);
                for file in files {
                    out.bytes(file);
                }
                out.u32(evict.len() as u32);
                for g in evict {
                    out.u32(g.x);
                    out.u32(g.y);
                }
            }
            ToWorker::Build {
                generation,
                revision,
                index,
                detailed,
                crops,
                eye,
                unload,
            } => {
                out.u8(3);
                out.u32(*generation);
                out.u64(*revision);
                out.u32(*index);
                out.u8(*detailed as u8 | (*crops as u8) << 1);
                out.f32(eye.x);
                out.f32(eye.y);
                out.f32(*unload);
            }
            ToWorker::Clear { generation } => {
                out.u8(4);
                out.u32(*generation);
            }
        }
        out.0
    }

    pub(crate) fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        let message = match r.u8()? {
            1 => ToWorker::Layer(r.bytes()?.to_vec()),
            2 => {
                let revision = r.u64()?;
                let files = (0..r.count(4)?)
                    .map(|_| r.bytes().map(<[u8]>::to_vec))
                    .collect::<Result<_, String>>()?;
                let evict = (0..r.count(8)?)
                    .map(|_| Ok(UVec2::new(r.u32()?, r.u32()?)))
                    .collect::<Result<_, String>>()?;
                ToWorker::Groups {
                    revision,
                    files,
                    evict,
                }
            }
            3 => {
                let (generation, revision, index) = (r.u32()?, r.u64()?, r.u32()?);
                let flags = r.u8()?;
                ToWorker::Build {
                    generation,
                    revision,
                    index,
                    detailed: flags & 1 != 0,
                    crops: flags & 2 != 0,
                    eye: Vec2::new(r.f32()?, r.f32()?),
                    unload: r.f32()?,
                }
            }
            4 => ToWorker::Clear {
                generation: r.u32()?,
            },
            kind => return Err(format!("no message to the Worker of kind {kind}")),
        };
        r.done()?;
        Ok(message)
    }
}

impl FromWorker {
    pub(super) fn write(&self) -> Vec<u8> {
        let mut out = Writer::default();
        match self {
            FromWorker::Built {
                generation,
                revision,
                index,
                built,
            } => {
                out.u8(1);
                out.u32(*generation);
                out.u64(*revision);
                out.u32(*index);
                write_built(&mut out, built);
            }
            FromWorker::Problem(why) => {
                out.u8(2);
                out.bytes(why.as_bytes());
            }
        }
        out.0
    }

    pub(super) fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        let message = match r.u8()? {
            1 => FromWorker::Built {
                generation: r.u32()?,
                revision: r.u64()?,
                index: r.u32()?,
                built: read_built(&mut r)?,
            },
            2 => FromWorker::Problem(String::from_utf8_lossy(r.bytes()?).into_owned()),
            kind => return Err(format!("no message from the Worker of kind {kind}")),
        };
        r.done()?;
        Ok(message)
    }
}

/// The Worker's side: its own map (drawn from only) and parts, the crops' outlines it
/// keeps, and what it's been asked, done one at a time (`work`) so a newer message can
/// drop older builds first (`ToWorker::Clear`).
#[derive(Default)]
pub(super) struct Builder {
    terrain: Option<Terrain>,
    parts: Option<Arc<Parts>>,
    /// The main thread's map's revision this one is at.
    revision: u64,
    outlines: Outlines,
    queue: VecDeque<ToWorker>,
    /// Builds asked for before this are dropped.
    generation: u32,
}

impl Builder {
    /// Takes a message (to do with `work`); a `Clear` at once.
    pub(super) fn take(&mut self, bytes: &[u8]) -> Result<(), String> {
        match ToWorker::read(bytes)? {
            ToWorker::Clear { generation } => {
                self.generation = generation;
                self.queue.retain(
                    |m| !matches!(m, ToWorker::Build { generation: g, .. } if *g < generation),
                );
                self.outlines.clear();
            }
            ToWorker::Layer(bytes) => {
                // (A new map: nothing asked for the one before matters.)
                self.queue.clear();
                self.queue.push_back(ToWorker::Layer(bytes));
            }
            message => self.queue.push_back(message),
        }
        Ok(())
    }

    /// Whether there's something to do.
    pub(super) fn busy(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Does the next thing asked: what to hand back, if anything.
    pub(super) fn work(&mut self) -> Option<FromWorker> {
        match self.queue.pop_front()? {
            ToWorker::Layer(bytes) => {
                let start = bevy::platform::time::Instant::now();
                match Terrain::from_layer(&bytes) {
                    Ok(terrain) => {
                        let terrain = terrain.drawn_only();
                        self.parts = Some(Arc::new(Parts::new(&terrain)));
                        self.terrain = Some(terrain);
                        self.revision = 0;
                        self.outlines.clear();
                        say(&format!(
                            "The Worker is on the map's layer ({} bytes, {:.2} s)",
                            bytes.len(),
                            start.elapsed().as_secs_f32()
                        ));
                        None
                    }
                    Err(why) => {
                        (self.terrain, self.parts) = (None, None);
                        Some(FromWorker::Problem(format!("The map's layer: {why}")))
                    }
                }
            }
            ToWorker::Groups {
                revision,
                files,
                evict,
            } => {
                let start = bevy::platform::time::Instant::now();
                let terrain = self.terrain.as_mut()?;
                let files: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
                if let Err(why) = terrain.change_groups(&files, &evict) {
                    return Some(FromWorker::Problem(format!("The map's groups: {why}")));
                }
                self.revision = revision;
                let parts = Parts::again(self.parts.as_deref(), terrain);
                self.parts = Some(Arc::new(parts));
                self.outlines.retain(|index| terrain.chunk_resident(index));
                say(&format!(
                    "The Worker: {} groups came, {} went, {} here ({:.0} ms)",
                    files.len(),
                    evict.len(),
                    terrain.groups_here().len(),
                    start.elapsed().as_secs_f32() * 1e3
                ));
                None
            }
            ToWorker::Build {
                generation,
                revision: _,
                index,
                detailed,
                crops,
                eye,
                unload,
            } => {
                if generation < self.generation {
                    return None;
                }
                let index = index as usize;
                let missed = |revision| FromWorker::Built {
                    generation,
                    revision,
                    index: index as u32,
                    built: Built {
                        origin: Vec3::ZERO,
                        meshes: Vec::new(),
                        outlines: Default::default(),
                        missed: true,
                    },
                };
                let (Some(terrain), Some(parts)) = (&self.terrain, &self.parts) else {
                    return Some(missed(self.revision));
                };
                if index >= terrain.chunk_count()
                    || !terrain.has_chunk(index)
                    || !parts.ready(index)
                {
                    return Some(missed(self.revision));
                }
                self.outlines.retain(|c| {
                    let (lo, hi) = terrain.chunk_bounds(c);
                    ((lo + hi) / 2.0).distance(eye) < unload
                });
                let options = Options { detailed, crops };
                let around = self.outlines.around(terrain, index);
                let mut built = build_chunk(parts, index, options, around);
                self.outlines.merge(std::mem::take(&mut built.outlines));
                if built.missed {
                    // (Not spawned: no need to hand its meshes over.)
                    return Some(missed(self.revision));
                }
                Some(FromWorker::Built {
                    generation,
                    revision: self.revision,
                    index: index as u32,
                    built,
                })
            }
            ToWorker::Clear { .. } => None,
        }
    }
}

/// Says something where the Worker's words go (the browser's console; natively the log).
fn say(what: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&what.into());
    #[cfg(not(target_arch = "wasm32"))]
    debug!("{what}");
}

/// Where chunks are built other than on this thread's pool (the web's Worker; in tests a
/// `Builder` in place of it): messages posted to it (`ToWorker`, written), and what came
/// back so far.
pub trait Remote: Send + Sync + 'static {
    fn post(&self, message: Vec<u8>);
    /// What came back since (`FromWorker`, written), until `budget` seconds have gone on
    /// taking it in (at least one).
    fn replies(&self, budget: f32) -> Vec<Vec<u8>>;
}

/// The Worker chunks are built by, if there is one (the web's page started it).
#[derive(Resource, Clone)]
pub struct Builders(pub Arc<dyn Remote>);

impl Builders {
    pub(crate) fn tell(&self, message: &ToWorker) {
        self.0.post(message.write());
    }
}

/// Tells the world's Worker (if any) `message`.
pub(crate) fn tell(world: &World, message: &ToWorker) {
    if let Some(builders) = world.get_resource::<Builders>() {
        builders.tell(message);
    }
}

/// A `Builder` on this thread in place of the Worker (tests): each message posted is
/// taken and worked on at once.
#[cfg(test)]
#[derive(Default)]
pub(super) struct InPlace {
    builder: std::sync::Mutex<Builder>,
    out: std::sync::Mutex<VecDeque<Vec<u8>>>,
}

#[cfg(test)]
impl Remote for InPlace {
    fn post(&self, message: Vec<u8>) {
        let mut builder = self.builder.lock().unwrap();
        builder.take(&message).expect("a message the Worker reads");
        while builder.busy() {
            if let Some(reply) = builder.work() {
                self.out.lock().unwrap().push_back(reply.write());
            }
        }
    }

    fn replies(&self, _: f32) -> Vec<Vec<u8>> {
        self.out.lock().unwrap().drain(..).collect()
    }
}

/// The JavaScript glue: on the page, the Worker the page started (`connect`); in the
/// Worker, what its script calls (`message`, `work`).
#[cfg(target_arch = "wasm32")]
pub mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use js_sys::{Array, ArrayBuffer, Uint8Array};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    use super::{Builder, Remote};

    thread_local! {
        /// The page's: the Worker, and what it handed back not taken in yet.
        static WORKER: RefCell<Option<web_sys::Worker>> = const { RefCell::new(None) };
        static INBOX: RefCell<VecDeque<ArrayBuffer>> = const { RefCell::new(VecDeque::new()) };
        /// The Worker's.
        static BUILDER: RefCell<Option<Builder>> = const { RefCell::new(None) };
    }

    /// Whether this runs in a Worker (no window): then it's the Worker's module, and
    /// the game doesn't start.
    pub fn in_worker() -> bool {
        web_sys::window().is_none()
    }

    /// The Worker the page started (`globalThis.carSimWorker`), listened to: the
    /// `Remote` to build chunks in, if there is one.
    pub fn connect() -> Option<super::Builders> {
        let global = js_sys::global();
        let worker = js_sys::Reflect::get(&global, &"carSimWorker".into()).ok()?;
        let worker: web_sys::Worker = worker.dyn_into().ok()?;
        let listen =
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(|event: web_sys::MessageEvent| {
                if let Ok(buffer) = event.data().dyn_into::<ArrayBuffer>() {
                    INBOX.with(|inbox| inbox.borrow_mut().push_back(buffer));
                }
            });
        worker.set_onmessage(Some(listen.as_ref().unchecked_ref()));
        listen.forget();
        WORKER.with(|w| *w.borrow_mut() = Some(worker));
        bevy::log::info!("Chunks are built in the Worker");
        Some(super::Builders(std::sync::Arc::new(Page)))
    }

    /// The page's side of the Worker.
    struct Page;

    impl Remote for Page {
        fn post(&self, message: Vec<u8>) {
            let buffer = transferable(&message);
            WORKER.with(|w| {
                if let Some(worker) = &*w.borrow() {
                    let _ = worker.post_message_with_transfer(&buffer, &Array::of1(&buffer));
                }
            });
        }

        fn replies(&self, budget: f32) -> Vec<Vec<u8>> {
            let start = bevy::platform::time::Instant::now();
            let mut out = Vec::new();
            INBOX.with(|inbox| {
                let mut inbox = inbox.borrow_mut();
                while let Some(buffer) = inbox.pop_front() {
                    out.push(Uint8Array::new(&buffer).to_vec());
                    if start.elapsed().as_secs_f32() >= budget {
                        break;
                    }
                }
            });
            out
        }
    }

    /// `bytes` in a buffer of their own, to hand over (the wasm memory can't be).
    fn transferable(bytes: &[u8]) -> ArrayBuffer {
        let array = Uint8Array::new_with_length(bytes.len() as u32);
        array.copy_from(bytes);
        array.buffer()
    }

    /// The Worker's script hands it a message (`ToWorker`, written).
    pub fn message(bytes: &[u8]) {
        BUILDER.with(|b| {
            let mut b = b.borrow_mut();
            let builder = b.get_or_insert_with(|| {
                std::panic::set_hook(Box::new(|info| {
                    web_sys::console::error_1(&format!("The Worker: {info}").into());
                }));
                super::say("The Worker started");
                Builder::default()
            });
            if let Err(why) = builder.take(bytes) {
                web_sys::console::error_1(&format!("The Worker: {why}").into());
            }
        });
    }

    /// The Worker's script asks it to do the next thing: whether there's more.
    pub fn work() -> bool {
        BUILDER.with(|b| {
            let mut b = b.borrow_mut();
            let Some(builder) = b.as_mut() else {
                return false;
            };
            if let Some(reply) = builder.work() {
                let buffer = transferable(&reply.write());
                let scope: web_sys::DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
                let _ = scope.post_message_with_transfer(&buffer, &Array::of1(&buffer));
            }
            builder.busy()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every message reads back as written; a damaged one is an error, never a panic.
    #[test]
    fn messages_to_and_from_the_worker_read_back() {
        let messages = [
            ToWorker::Layer(vec![1, 2, 3]),
            ToWorker::Groups {
                revision: 7,
                files: vec![vec![9; 10], Vec::new()],
                evict: vec![UVec2::new(3, 4)],
            },
            ToWorker::Build {
                generation: 2,
                revision: 7,
                index: 1234,
                detailed: true,
                crops: false,
                eye: Vec2::new(-12.5, 3000.25),
                unload: 600.0,
            },
            ToWorker::Clear { generation: 3 },
        ];
        for message in &messages {
            let bytes = message.write();
            assert_eq!(&ToWorker::read(&bytes).unwrap(), message);
            for n in 0..bytes.len() {
                assert!(ToWorker::read(&bytes[..n]).is_err());
            }
            let mut longer = bytes.clone();
            longer.push(0);
            assert!(ToWorker::read(&longer).is_err());
        }
        let problem = FromWorker::Problem("no".into()).write();
        assert!(matches!(FromWorker::read(&problem), Ok(FromWorker::Problem(p)) if p == "no"));
        assert!(FromWorker::read(&[9]).is_err() && ToWorker::read(&[]).is_err());
    }
}
