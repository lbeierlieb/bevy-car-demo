//! The builder of the map's chunk meshes, off the main thread (see "The map's chunks" in
//! the `visuals` skill): the same code and messages on every platform. On the web it's
//! the same wasm module started a second time in a Web Worker (`web/worker.js`, given the
//! compiled module by `web/index.html`), with no Bevy app, only a `Builder`; natively a
//! thread of its own (`native`), building a few chunks side by side. The main thread
//! hands it the map as it streams it (`ToWorker::Layer`, `ToWorker::Groups`: the same
//! files, into a map of its own drawn from only, `Terrain::drawn_only`, and its own
//! `Parts`, made again there after each batch) and asks for chunks (`ToWorker::Build`,
//! the camera's place and the graphics options with each); it hands back each chunk's
//! meshes as one buffer (`FromWorker::Built`, `arrays`; on the web transferred), which
//! the main thread spawns (`scenery::stream`). It also makes groups' collision boxes
//! for the main thread's map (`ToWorker::Boxes`, before any build waiting: those near
//! our car, `net::map_stream`), handed back as a tile's arrays (`BoxesMade`), and the
//! crops' tufts near the camera (`ToWorker::Tufts`, a queue of their own worked on only
//! when nothing else is: `crops::TuftBuilder`), handed back a tile's mesh at a time. A
//! map read whole (natively only: the editors, the game's empty start, the tests) is
//! handed over as it is (`Builders::whole`), not as files.
//!
//! The fetching stays on the main thread (`net::map_stream`): where the map is wanted
//! (the car, a watched one, the prediction holding) is the main thread's to know, and a
//! fetch costs it nothing but the bytes, which it needs anyway for the physics.
//!
//! The tests also stand a `Builder` on the main thread in for it (`InPlace`), every
//! message written and read.

use std::collections::VecDeque;
use std::sync::Arc;

use bevy::prelude::*;

use super::arrays::{
    Reader, Writer, read_built, read_mesh, read_tile, write_built, write_mesh, write_tile,
};
use super::{Built, Options, Outlines, Parts, build_chunk};
use crate::crops::{TuftBuilder, TuftMade};
use crate::graphics::Trees;
use crate::physics::collision::TileParts;
use crate::terrain::Terrain;

/// Groups (`ToWorker::Boxes`, `FromWorker::Boxes`).
fn write_groups(out: &mut Writer, groups: &[UVec2]) {
    out.u32(groups.len() as u32);
    for g in groups {
        out.u32(g.x);
        out.u32(g.y);
    }
}

fn read_groups(r: &mut Reader) -> Result<Vec<UVec2>, String> {
    (0..r.count(8)?)
        .map(|_| Ok(UVec2::new(r.u32()?, r.u32()?)))
        .collect()
}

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
        trees: Trees,
        ground: bool,
        foliage: bool,
        eye: Vec2,
        unload: f32,
    },
    /// Every build asked for before `generation` dropped (the graphics changed, the map
    /// was switched).
    Clear { generation: u32 },
    /// Make these groups' collision boxes (`Terrain::group_boxes`) for the main thread's
    /// map at `revision` (taken before any chunk's build: our car may be waiting for them).
    Boxes { revision: u64, groups: Vec<UVec2> },
    /// Make these tiles of crops' tufts (`crops::TuftBuilder`), nearest first, the camera
    /// at `eye`: the list replaces the one before (those not made yet and not in it
    /// dropped); worked on only when there's nothing else to do.
    Tufts {
        generation: u32,
        eye: Vec2,
        tiles: Vec<IVec2>,
    },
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
    /// Groups' collision boxes (`ToWorker::Boxes`).
    Boxes(BoxesMade),
    /// A tile of tufts (`ToWorker::Tufts`).
    Tuft(Box<TuftMade>),
}

/// Groups' collision boxes asked for at `revision` (`ToWorker::Boxes`): each made one
/// with whether some were left out for ground that isn't here, and those not made (not
/// here, or the map not at that revision any more: asked again if still wanted).
pub(crate) struct BoxesMade {
    pub revision: u64,
    pub made: Vec<(UVec2, bool, TileParts)>,
    pub missed: Vec<UVec2>,
}

impl BoxesMade {
    /// What the builder handed back (`Builders::reply` with `Reply::Boxes`), if it's boxes.
    pub(crate) fn read(bytes: &[u8]) -> Result<Option<Self>, String> {
        match FromWorker::read(bytes)? {
            FromWorker::Boxes(boxes) => Ok(Some(boxes)),
            _ => Ok(None),
        }
    }
}

/// What `FromWorker::write` begins with: a chunk's build (or a problem), collision boxes
/// or a tile of tufts (`Builders` sorts them for their readers, `Reply`).
const BOXES: u8 = 3;
const TUFT: u8 = 4;

impl TuftMade {
    /// What the builder handed back (`Builders::reply` with `Reply::Tufts`).
    pub(crate) fn read(bytes: &[u8]) -> Result<Self, String> {
        match FromWorker::read(bytes)? {
            FromWorker::Tuft(made) => Ok(*made),
            _ => Err("not a tile of tufts".into()),
        }
    }
}

/// Whose a reply from the builder is (`Builders::reply`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reply {
    /// A chunk's build or a problem (`scenery::stream`).
    Chunks,
    /// Collision boxes (`net::map_stream`).
    Boxes,
    /// A tile of tufts (`crops::stream_tufts`).
    Tufts,
}

impl Reply {
    fn of(bytes: &[u8]) -> Self {
        match bytes.first() {
            Some(&BOXES) => Reply::Boxes,
            Some(&TUFT) => Reply::Tufts,
            _ => Reply::Chunks,
        }
    }
}

impl ToWorker {
    /// A `ToWorker::Layer` written straight from the file (borrowed: not copied into a
    /// message first).
    pub(crate) fn write_layer(file: &[u8]) -> Vec<u8> {
        let mut out = Writer(Vec::with_capacity(1 + 4 + file.len()));
        out.u8(1);
        out.bytes(file);
        out.0
    }

    /// A `ToWorker::Groups` written straight from the files (borrowed: none copied into a
    /// message first), its room made at once.
    pub(crate) fn write_groups<'a>(
        revision: u64,
        files: impl Iterator<Item = &'a [u8]> + Clone,
        evict: &[UVec2],
    ) -> Vec<u8> {
        let size = 1 + 8 + 4 + files.clone().map(|f| 4 + f.len()).sum::<usize>() + 4;
        let mut out = Writer(Vec::with_capacity(size + 8 * evict.len()));
        out.u8(2);
        out.u64(revision);
        out.u32(files.clone().count() as u32);
        for file in files {
            out.bytes(file);
        }
        out.u32(evict.len() as u32);
        for g in evict {
            out.u32(g.x);
            out.u32(g.y);
        }
        out.0
    }

    pub(crate) fn write(&self) -> Vec<u8> {
        let mut out = Writer::default();
        match self {
            ToWorker::Layer(bytes) => return Self::write_layer(bytes),
            ToWorker::Groups {
                revision,
                files,
                evict,
            } => {
                let files = files.iter().map(Vec::as_slice);
                return Self::write_groups(*revision, files, evict);
            }
            ToWorker::Build {
                generation,
                revision,
                index,
                detailed,
                crops,
                trees,
                ground,
                foliage,
                eye,
                unload,
            } => {
                out.u8(3);
                out.u32(*generation);
                out.u64(*revision);
                out.u32(*index);
                out.u8(*detailed as u8
                    | (*crops as u8) << 1
                    | (*ground as u8) << 2
                    | (*trees as u8) << 3
                    | (*foliage as u8) << 7);
                out.f32(eye.x);
                out.f32(eye.y);
                out.f32(*unload);
            }
            ToWorker::Clear { generation } => {
                out.u8(4);
                out.u32(*generation);
            }
            ToWorker::Boxes { revision, groups } => {
                out.u8(5);
                out.u64(*revision);
                write_groups(&mut out, groups);
            }
            ToWorker::Tufts {
                generation,
                eye,
                tiles,
            } => {
                out.u8(6);
                out.u32(*generation);
                out.f32(eye.x);
                out.f32(eye.y);
                out.u32(tiles.len() as u32);
                for t in tiles {
                    out.u32(t.x as u32);
                    out.u32(t.y as u32);
                }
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
                let trees = flags >> 3 & 15;
                let trees = (Trees::ALL.get(usize::from(trees)).copied())
                    .ok_or_else(|| format!("no trees {trees}"))?;
                ToWorker::Build {
                    generation,
                    revision,
                    index,
                    detailed: flags & 1 != 0,
                    crops: flags & 2 != 0,
                    trees,
                    ground: flags & 4 != 0,
                    foliage: flags & 128 != 0,
                    eye: Vec2::new(r.f32()?, r.f32()?),
                    unload: r.f32()?,
                }
            }
            4 => ToWorker::Clear {
                generation: r.u32()?,
            },
            5 => ToWorker::Boxes {
                revision: r.u64()?,
                groups: read_groups(&mut r)?,
            },
            6 => ToWorker::Tufts {
                generation: r.u32()?,
                eye: Vec2::new(r.f32()?, r.f32()?),
                tiles: (0..r.count(8)?)
                    .map(|_| Ok(IVec2::new(r.u32()? as i32, r.u32()? as i32)))
                    .collect::<Result<_, String>>()?,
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
            FromWorker::Boxes(BoxesMade {
                revision,
                made,
                missed,
            }) => {
                out.u8(BOXES);
                out.u64(*revision);
                out.u32(made.len() as u32);
                for (g, partial, tile) in made {
                    out.u32(g.x);
                    out.u32(g.y);
                    out.u8(*partial as u8);
                    write_tile(&mut out, tile);
                }
                write_groups(&mut out, missed);
            }
            FromWorker::Tuft(made) => {
                let TuftMade {
                    generation,
                    revision,
                    tile,
                    mesh,
                } = &**made;
                out.u8(TUFT);
                out.u32(*generation);
                out.u64(*revision);
                out.u32(tile.x as u32);
                out.u32(tile.y as u32);
                match mesh {
                    None => out.u8(0),
                    Some(None) => out.u8(1),
                    Some(Some(mesh)) => {
                        out.u8(2);
                        write_mesh(&mut out, mesh);
                    }
                }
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
            BOXES => {
                let revision = r.u64()?;
                let made = (0..r.count(9)?)
                    .map(|_| {
                        let g = UVec2::new(r.u32()?, r.u32()?);
                        Ok((g, r.u8()? != 0, read_tile(&mut r)?))
                    })
                    .collect::<Result<_, String>>()?;
                FromWorker::Boxes(BoxesMade {
                    revision,
                    made,
                    missed: read_groups(&mut r)?,
                })
            }
            TUFT => {
                let (generation, revision) = (r.u32()?, r.u64()?);
                let tile = IVec2::new(r.u32()? as i32, r.u32()? as i32);
                let mesh = match r.u8()? {
                    0 => None,
                    1 => Some(None),
                    2 => Some(Some(read_mesh(&mut r)?)),
                    n => return Err(format!("a tile of tufts of kind {n}")),
                };
                FromWorker::Tuft(Box::new(TuftMade {
                    generation,
                    revision,
                    tile,
                    mesh,
                }))
            }
            kind => return Err(format!("no message from the Worker of kind {kind}")),
        };
        r.done()?;
        Ok(message)
    }
}

/// The Worker's side: its own map (drawn from only) and parts, the crops' outlines it
/// keeps, and what it's been asked, done one at a time (`work`) so a newer message can
/// drop older builds first (`ToWorker::Clear`); the tufts' tiles in a queue of their own,
/// worked on when nothing else is to do.
#[derive(Default)]
pub(super) struct Builder {
    terrain: Option<Terrain>,
    parts: Option<Arc<Parts>>,
    /// Whether the parts are to be made again (groups came or went) before the next build:
    /// not at once, so collision boxes asked meanwhile come first.
    parts_due: bool,
    /// The main thread's map's revision this one is at.
    revision: u64,
    outlines: Outlines,
    queue: VecDeque<ToWorker>,
    /// Builds asked for before this are dropped.
    generation: u32,
    tufts: TuftBuilder,
}

/// A chunk's build, ready to run (on any thread: `Builder::begin`).
struct Job {
    generation: u32,
    index: usize,
    options: Options,
    outlines: Outlines,
    parts: Arc<Parts>,
}

impl Job {
    fn run(&mut self) -> Built {
        let outlines = std::mem::take(&mut self.outlines);
        build_chunk(&self.parts, self.index, self.options, outlines)
    }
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
            ToWorker::Tufts {
                generation,
                eye,
                tiles,
            } => self.tufts.ask(generation, eye, tiles),
            boxes @ ToWorker::Boxes { .. } => {
                // (Before the builds waiting, after the rest: the map's groups the main
                // thread had when it asked come first.)
                let at = (self.queue.iter())
                    .rposition(|m| !matches!(m, ToWorker::Build { .. }))
                    .map_or(0, |k| k + 1);
                self.queue.insert(at, boxes);
            }
            message => self.queue.push_back(message),
        }
        Ok(())
    }

    /// Whether there's something to do.
    pub(super) fn busy(&self) -> bool {
        !self.queue.is_empty() || (self.terrain.is_some() && self.tufts.busy())
    }

    /// Does the next thing asked (a piece of the tufts' work when nothing else is): what to
    /// hand back, if anything.
    pub(super) fn work(&mut self) -> Option<FromWorker> {
        let Some(message) = self.queue.pop_front() else {
            let terrain = self.terrain.as_ref()?;
            return self
                .tufts
                .piece(terrain, self.revision)
                .map(|made| FromWorker::Tuft(Box::new(made)));
        };
        match message {
            ToWorker::Layer(bytes) => {
                let start = bevy::platform::time::Instant::now();
                match Terrain::from_layer(&bytes) {
                    Ok(terrain) => {
                        let terrain = terrain.drawn_only();
                        self.parts = Some(Arc::new(Parts::new(&terrain)));
                        self.parts_due = false;
                        self.terrain = Some(terrain);
                        self.revision = 0;
                        self.outlines.clear();
                        self.tufts.new_map();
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
                self.parts_due = true;
                self.outlines.retain(|index| terrain.chunk_resident(index));
                self.tufts.groups_changed(terrain, !evict.is_empty());
                say(&format!(
                    "The Worker: {} groups came, {} went, {} here ({:.0} ms)",
                    files.len(),
                    evict.len(),
                    terrain.groups_here().len(),
                    start.elapsed().as_secs_f32() * 1e3
                ));
                None
            }
            build @ ToWorker::Build { .. } => match self.begin(build) {
                Ok(mut job) => {
                    let built = job.run();
                    Some(self.end(job, built))
                }
                Err(reply) => reply,
            },
            // (Taken at once, never queued.)
            ToWorker::Clear { .. } | ToWorker::Tufts { .. } => None,
            ToWorker::Boxes { revision, groups } => Some(self.boxes(revision, groups)),
        }
    }

    /// Groups' collision boxes (`ToWorker::Boxes`), made on its map if that's at
    /// `revision` (the main thread's when it asked).
    fn boxes(&self, revision: u64, groups: Vec<UVec2>) -> FromWorker {
        let _span = crate::profile_span!("map: boxes made (builder)");
        let (mut made, mut missed) = (Vec::new(), Vec::new());
        for g in groups {
            let boxes = (self.terrain.as_ref())
                .filter(|_| self.revision == revision)
                .and_then(|terrain| terrain.group_boxes(g));
            match boxes {
                Some((tile, partial)) => made.push((g, partial, tile.parts())),
                None => missed.push(g),
            }
        }
        FromWorker::Boxes(BoxesMade {
            revision,
            made,
            missed,
        })
    }

    /// A map read whole, as it is (natively: `Builders::whole`): a map of its own from it,
    /// everything asked before dropped.
    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub(super) fn whole(&mut self, mut terrain: Terrain) {
        let start = bevy::platform::time::Instant::now();
        terrain.obstacles = Default::default();
        self.queue.clear();
        self.parts = Some(Arc::new(Parts::new(&terrain)));
        self.parts_due = false;
        self.revision = terrain.revision();
        self.terrain = Some(terrain);
        self.outlines.clear();
        self.tufts.new_map();
        say(&format!(
            "The chunks' builder is on a map read whole ({:.2} s)",
            start.elapsed().as_secs_f32()
        ));
    }

    /// A chunk's build asked for (`ToWorker::Build`), ready to run on any thread; or what
    /// to hand back at once (its chunk not here, or not all it needs known), if anything
    /// (an older generation's: nothing).
    fn begin(&mut self, message: ToWorker) -> Result<Job, Option<FromWorker>> {
        let ToWorker::Build {
            generation,
            revision: _,
            index,
            detailed,
            crops,
            trees,
            ground,
            foliage,
            eye,
            unload,
        } = message
        else {
            return Err(None);
        };
        if generation < self.generation {
            return Err(None);
        }
        self.parts_again();
        let index = index as usize;
        let (Some(terrain), Some(parts)) = (&self.terrain, &self.parts) else {
            return Err(Some(self.missed(generation, index)));
        };
        if index >= terrain.chunk_count() || !terrain.has_chunk(index) || !parts.ready(index) {
            return Err(Some(self.missed(generation, index)));
        }
        self.outlines.retain(|c| {
            let (lo, hi) = terrain.chunk_bounds(c);
            ((lo + hi) / 2.0).distance(eye) < unload
        });
        Ok(Job {
            generation,
            index,
            options: Options {
                detailed,
                crops,
                trees,
                ground,
                foliage,
            },
            outlines: self.outlines.around(terrain, index),
            parts: parts.clone(),
        })
    }

    /// The parts made again if groups came or went since (`parts_due`).
    fn parts_again(&mut self) {
        if let (true, Some(terrain)) = (self.parts_due, &self.terrain) {
            let _span = crate::profile_span!("scenery's parts again");
            self.parts = Some(Arc::new(Parts::again(self.parts.as_deref(), terrain)));
        }
        self.parts_due = false;
    }

    /// What to hand back of `job`, built (`built`): the crops' outlines it made kept.
    fn end(&mut self, job: Job, mut built: Built) -> FromWorker {
        self.outlines.merge(std::mem::take(&mut built.outlines));
        if built.missed {
            // (Not spawned: no need to hand its meshes over.)
            return self.missed(job.generation, job.index);
        }
        FromWorker::Built {
            generation: job.generation,
            revision: self.revision,
            index: job.index as u32,
            built,
        }
    }

    /// Chunk `index` not built: it needed a chunk that isn't here, or a part of it isn't
    /// known yet.
    fn missed(&self, generation: u32, index: usize) -> FromWorker {
        FromWorker::Built {
            generation,
            revision: self.revision,
            index: index as u32,
            built: Built {
                origin: Vec3::ZERO,
                meshes: Vec::new(),
                placed: None,
                growth: None,
                outlines: Default::default(),
                missed: true,
            },
        }
    }

    /// Natively: as `work`, but up to `threads` chunks' builds next in the queue side by
    /// side (each on a thread of its own, the first on this one), what to hand back of
    /// each.
    #[cfg(not(target_arch = "wasm32"))]
    fn work_side_by_side(&mut self, threads: usize) -> Vec<FromWorker> {
        let mut out = Vec::new();
        let mut jobs = Vec::new();
        while jobs.len() < threads && matches!(self.queue.front(), Some(ToWorker::Build { .. })) {
            let build = self.queue.pop_front().expect("a build");
            match self.begin(build) {
                Ok(job) => jobs.push(job),
                Err(reply) => out.extend(reply),
            }
        }
        if jobs.is_empty() {
            return out.into_iter().chain(self.work()).collect();
        }
        let built: Vec<Built> = std::thread::scope(|scope| {
            let (first, others) = jobs.split_first_mut().expect("a job");
            let others: Vec<_> = (others.iter_mut())
                .map(|job| {
                    std::thread::Builder::new()
                        .name("chunk builder".into())
                        .spawn_scoped(scope, move || job.run())
                        .expect("couldn't start a thread")
                })
                .collect();
            let mut built = vec![first.run()];
            for thread in others {
                built.push(
                    thread
                        .join()
                        .unwrap_or_else(|p| std::panic::resume_unwind(p)),
                );
            }
            built
        });
        for (job, built) in jobs.into_iter().zip(built) {
            out.push(self.end(job, built));
        }
        out
    }
}

/// Says something where the Worker's words go (the browser's console; natively the log).
fn say(what: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&what.into());
    #[cfg(not(target_arch = "wasm32"))]
    debug!("{what}");
}

/// Where chunks are built (the web's Worker, natively a thread, in tests also a `Builder`
/// in place of it): messages posted to it (`ToWorker`, written), and what it handed back.
pub trait Remote: Send + Sync + 'static {
    fn post(&self, message: Vec<u8>);
    /// A map read whole handed over as it is (natively; the web has none).
    fn whole(&self, _terrain: &Terrain) {}
    /// The next thing it handed back (`FromWorker`, written), if any.
    fn reply(&self) -> Option<Vec<u8>>;
}

/// The builder chunks are built by (natively the scenery's thread, `native::start`; on
/// the web the Worker the page started, if it did), and what it handed back sorted for
/// their readers: the chunks' (`scenery::stream`) and the collision boxes'
/// (`net::map_stream`).
#[derive(Resource, Clone)]
pub struct Builders {
    remote: Arc<dyn Remote>,
    sorted: Arc<std::sync::Mutex<[VecDeque<Vec<u8>>; 3]>>,
}

impl Builders {
    pub fn new(remote: Arc<dyn Remote>) -> Self {
        Self {
            remote,
            sorted: Default::default(),
        }
    }

    /// Natively, a builder on a thread of its own (as the scenery starts it), for tests
    /// without the scenery that stream the map.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn on_thread() -> Self {
        native::start()
    }

    /// A builder on this thread, each message worked on as it's posted (tests).
    #[cfg(test)]
    pub fn in_place() -> Self {
        Self::new(Arc::new(InPlace::default()))
    }

    pub(crate) fn tell(&self, message: &ToWorker) {
        self.remote.post(message.write());
    }

    /// Tells it a message already written (`ToWorker::write_groups`).
    pub(crate) fn tell_written(&self, message: Vec<u8>) {
        self.remote.post(message);
    }

    /// The next thing it handed back (`FromWorker`, written) for `whose`.
    pub(crate) fn reply(&self, whose: Reply) -> Option<Vec<u8>> {
        let mut sorted = self.sorted.lock().unwrap();
        if let Some(bytes) = sorted[whose as usize].pop_front() {
            return Some(bytes);
        }
        while let Some(bytes) = self.remote.reply() {
            let kind = Reply::of(&bytes);
            if kind == whose {
                return Some(bytes);
            }
            sorted[kind as usize].push_back(bytes);
        }
        None
    }

    /// Hands it `terrain`, a map read whole (not streamed: no files to tell it).
    pub(crate) fn whole(&self, terrain: &Terrain) {
        self.remote.whole(terrain);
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
impl InPlace {
    fn work(&self, builder: &mut Builder) {
        while builder.busy() {
            if let Some(reply) = builder.work() {
                self.out.lock().unwrap().push_back(reply.write());
            }
        }
    }
}

#[cfg(test)]
impl Remote for InPlace {
    fn post(&self, message: Vec<u8>) {
        let mut builder = self.builder.lock().unwrap();
        builder.take(&message).expect("a message the Worker reads");
        self.work(&mut builder);
    }

    fn whole(&self, terrain: &Terrain) {
        let mut builder = self.builder.lock().unwrap();
        builder.whole(terrain.clone());
        self.work(&mut builder);
    }

    fn reply(&self) -> Option<Vec<u8>> {
        self.out.lock().unwrap().pop_front()
    }
}

/// Natively the builder is a thread of its own, building up to `threads()` chunks side by
/// side (as many as bevy's async compute threads, which built them before).
#[cfg(not(target_arch = "wasm32"))]
pub(super) mod native {
    use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
    use std::sync::{Arc, Mutex};

    use bevy::prelude::*;

    use super::{Builder, Builders, Remote};
    use crate::terrain::Terrain;

    /// How many chunks it builds side by side: a quarter of the cores, 1 to 4 (bevy's
    /// async compute threads).
    fn threads() -> usize {
        (std::thread::available_parallelism().map_or(1, |n| n.get()) / 4).clamp(1, 4)
    }

    /// How many chunks are asked of it at a time: one more than it builds side by side,
    /// so it has the next ready.
    pub(in crate::scenery) fn in_flight() -> usize {
        threads() + 1
    }

    /// What the main thread hands it.
    enum In {
        Message(Vec<u8>),
        Whole(Box<Terrain>),
    }

    /// The main thread's side of it.
    struct Thread {
        to: Sender<In>,
        from: Mutex<Receiver<Vec<u8>>>,
    }

    /// Starts the builder's thread (it ends with its `Builders`).
    pub(in crate::scenery) fn start() -> Builders {
        let (to, inbox) = channel();
        let (outbox, from) = channel();
        let threads = threads();
        std::thread::Builder::new()
            .name("chunk builder".into())
            .spawn(move || run(inbox, outbox, threads))
            .expect("couldn't start the chunks' builder");
        Builders::new(Arc::new(Thread {
            to,
            from: Mutex::new(from),
        }))
    }

    /// The builder's thread: whatever came first (waiting while there's nothing to do),
    /// then the next thing asked (a few builds side by side), until the main thread's side
    /// is gone.
    fn run(inbox: Receiver<In>, outbox: Sender<Vec<u8>>, threads: usize) {
        let mut builder = Builder::default();
        let take = |builder: &mut Builder, message: In| match message {
            In::Message(bytes) => {
                if let Err(why) = builder.take(&bytes) {
                    error!("The chunks' builder: {why}");
                }
            }
            In::Whole(terrain) => builder.whole(*terrain),
        };
        loop {
            if !builder.busy() {
                match inbox.recv() {
                    Ok(message) => take(&mut builder, message),
                    Err(_) => return,
                }
            }
            loop {
                match inbox.try_recv() {
                    Ok(message) => take(&mut builder, message),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            for reply in builder.work_side_by_side(threads) {
                if outbox.send(reply.write()).is_err() {
                    return;
                }
            }
        }
    }

    const STOPPED: &str = "The chunks' builder stopped (see above)";

    impl Thread {
        fn send(&self, message: In) {
            self.to.send(message).expect(STOPPED);
        }
    }

    impl Remote for Thread {
        fn post(&self, message: Vec<u8>) {
            self.send(In::Message(message));
        }

        fn whole(&self, terrain: &Terrain) {
            self.send(In::Whole(Box::new(terrain.without_obstacles())));
        }

        fn reply(&self) -> Option<Vec<u8>> {
            match self.from.lock().unwrap().try_recv() {
                Ok(bytes) => Some(bytes),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => panic!("{STOPPED}"),
            }
        }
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
        Some(super::Builders::new(std::sync::Arc::new(Page)))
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

        fn reply(&self) -> Option<Vec<u8>> {
            let buffer = INBOX.with(|inbox| inbox.borrow_mut().pop_front())?;
            Some(Uint8Array::new(&buffer).to_vec())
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
                trees: Trees::Detailed,
                ground: true,
                foliage: true,
                eye: Vec2::new(-12.5, 3000.25),
                unload: 600.0,
            },
            ToWorker::Clear { generation: 3 },
            ToWorker::Boxes {
                revision: 9,
                groups: vec![UVec2::new(1, 2), UVec2::new(30, 4)],
            },
            ToWorker::Tufts {
                generation: 3,
                eye: Vec2::new(-7.5, 12.0),
                tiles: vec![IVec2::new(-1, 2), IVec2::new(300, -40)],
            },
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
        // Collision boxes: a tile to the bit (a damaged one an error).
        let upright = |x: f32| crate::physics::collision::Upright {
            center: Vec2::new(x, -3.5),
            half: Vec2::new(1.0, 0.25),
            bottom: -0.5,
            top: 4.0,
            angle: 0.3,
        };
        let tile = crate::physics::collision::Tile::new(
            vec![((0, 7, 0), upright(1.0)), ((4, 9, 2), upright(40.0))],
            8.0,
        );
        let boxes = FromWorker::Boxes(BoxesMade {
            revision: 4,
            made: vec![(UVec2::new(5, 6), true, tile.parts())],
            missed: vec![UVec2::new(7, 8)],
        })
        .write();
        let Ok(Some(back)) = BoxesMade::read(&boxes) else {
            panic!("boxes didn't read back");
        };
        assert!(back.revision == 4 && back.missed == [UVec2::new(7, 8)]);
        let (g, partial, parts) = back.made.into_iter().next().unwrap();
        assert!(g == UVec2::new(5, 6) && partial);
        let again = crate::physics::collision::Tile::from_parts(parts).unwrap();
        let bits = |t: &crate::physics::collision::Tile| format!("{:?}", t.parts());
        assert_eq!(bits(&again), bits(&tile));
        for n in 0..boxes.len() {
            assert!(FromWorker::read(&boxes[..n]).is_err());
        }
        // A tile of tufts: its mesh to the bit, none, or missed.
        let mut mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[1.0f32, -2.5, 3.25]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.5f32, 0.75]; 3]);
        mesh.insert_indices(bevy::mesh::Indices::U32(vec![0, 1, 2]));
        for made in [None, Some(None), Some(Some(mesh))] {
            let expected = made.as_ref().map(|m| m.as_ref().map(|m| format!("{m:?}")));
            let bytes = FromWorker::Tuft(Box::new(TuftMade {
                generation: 2,
                revision: 11,
                tile: IVec2::new(-3, 40),
                mesh: made,
            }))
            .write();
            let back = TuftMade::read(&bytes).unwrap();
            assert!(back.generation == 2 && back.revision == 11);
            assert_eq!(back.tile, IVec2::new(-3, 40));
            let got = back
                .mesh
                .as_ref()
                .map(|m| m.as_ref().map(|m| format!("{m:?}")));
            assert_eq!(got, expected);
            for n in 0..bytes.len() {
                assert!(FromWorker::read(&bytes[..n]).is_err());
            }
        }
        let mut damaged = tile.parts();
        damaged.items[0] = 99;
        assert!(crate::physics::collision::Tile::from_parts(damaged).is_err());
    }
}
