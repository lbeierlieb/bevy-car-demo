//! A map in groups of chunks, the one form of every map read (see "Streaming the map" in
//! `src/editor/CLAUDE.md`): the whole map file split into a whole-map layer and a file per
//! group of `GROUP` × `GROUP` chunks (`Terrain::split`), and a `Terrain` made from the
//! layer with any groups here, added and evicted as the game goes (`Terrain::from_layer`,
//! `change_groups`); a map read whole is split in memory with every group here
//! (`whole.rs`, `Terrain::parse`).
//!
//! What a streamed map answers on the chunks here is what the whole map answers there, to
//! the bit: a group carries its chunks as the whole map holds them after the parse (the
//! sides two chunks share already made one, the cells' splits found) and every area thing
//! that reaches within `MARGIN` of its chunks or whose making needs ground there (houses,
//! shapes, fences, plants, things, lanterns, drives, gates), each with its place in the
//! whole map's list. The roads, corners (settled), lots, patches, rails and power lines are
//! the layer's, for the whole map, and so is what the game needs of the whole map beyond
//! the chunks here (`Overview`). Groups coming and going count up `Terrain::revision`,
//! which what's made of the chunks here follows; the game changes them with
//! `change_groups`. The road grid and the obstacles are built from what's
//! here: a block of the grid as the whole map's; an obstacle only where all the ground it
//! stands on is here, then exactly the whole map's, in the whole map's order (`Key`).
//! A query that needs a chunk that isn't here says so: `MISSING` heights, and
//! `watch_missing`.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::obstacles::Key;
use crate::physics::collision::{Obstacles, Tile, Upright};

mod follow;
mod overview;
mod read;
#[cfg(test)]
pub(crate) mod tests;
mod whole;
mod write;

pub use follow::{ByGroup, Followed, Following, to_redo};
pub use overview::Overview;
pub use write::Split;

/// A group is this many chunks a side (of the rectangle round the map, from its corner).
pub const GROUP: usize = 4;
/// A group carries every area thing reaching within this far of its chunks (m): more than
/// any thing's making samples the ground beyond its outline or box (a building's fitted
/// box, a tree mask's reach round a thing: `trees::RoadMask`).
pub const MARGIN: f32 = 16.0;
/// The layer's file in the map's folder (`folder`).
pub const LAYER: &str = "layer.bin";

/// The folder a map's layer and groups are in: its fingerprint (as the server's `MapIs`
/// says it), in hex, and the files' layout's version (so files cached for good of an
/// older layout are never asked for again).
pub fn folder(fingerprint: u64) -> String {
    format!("{fingerprint:016x}-{}", write::VERSION)
}

/// Group `g`'s file in the map's folder.
pub fn group_file(g: UVec2) -> String {
    format!("{}_{}.bin", g.x, g.y)
}

/// The terrain's lists of area things a streamed map keeps per group (`Terrain::id`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Buildings,
    Shapes,
    Fences,
    Plants,
    Things,
    Lanterns,
    Drives,
    Gates,
}

const LISTS: usize = 8;

/// A streamed map's state (`Terrain::stream`): the layer's whole-map facts and the groups
/// here.
#[derive(Clone)]
pub(super) struct Streamed {
    /// Groups along x and z (over the rectangle round the map).
    groups_x: usize,
    groups_z: usize,
    /// Per chunk of the rectangle: its step (a chunk that's out: the nearest's on the map),
    /// and the chunk on the map its ground is drawn from (itself if on the map).
    steps: Vec<u8>,
    nearest: Vec<u32>,
    /// The whole map's lowest ground on its outline (`Terrain::edge_low`).
    edge_low: f32,
    /// The farthest any area thing's ground reaches from a point on it (m; `settled`).
    reach: f32,
    /// How many of each list the whole map has.
    totals: [u32; LISTS],
    /// The groups here, by their index (row-major in z).
    groups: BTreeMap<u32, Arc<Group>>,
    /// Per list, each item's place in the whole map's (as the terrain's lists hold them:
    /// the groups' together, ascending).
    ids: [Vec<u32>; LISTS],
    /// What the game needs of the whole map beyond the chunks here (the layer's; none on
    /// a map read whole, `into_groups`: its consumers work it out themselves).
    overview: Option<Arc<Overview>>,
    /// How often groups came or went (`Terrain::revision`).
    revision: u64,
    /// Each road's points' box (corners), so what looks at a window of the map passes the
    /// roads far off by (`Terrain::road_bounds`).
    road_bounds: Arc<Vec<(Vec2, Vec2)>>,
    /// The whole map's edge barricades (`Terrain::edge_barricades`), found once.
    barricades: Arc<Vec<crate::events::barriers::Barrier>>,
    /// Whether obstacles are made (not for a map only drawn: `Terrain::drawn_only`).
    solid: bool,
    /// The collision boxes of groups here (some of them: the game keeps only those near
    /// its car, made by the chunks' builder; every group's on a map read whole and where
    /// `Changing` makes them itself), by the group's index.
    boxes: BTreeMap<u32, Boxed>,
    /// The layer's obstacles on the chunks here (parapets, piers, barricades), and the
    /// revision they were made at.
    layer_tile: Option<(u64, Arc<Tile>)>,
    /// On a map read whole, every chunk's ways (as `Terrain::chunks`), once asked for
    /// (`Terrain::ways`).
    ways: Arc<std::sync::OnceLock<Vec<Vec<u8>>>>,
    /// A map read whole (`into_groups`): every group here for good, the things only in
    /// the terrain's lists (the groups carry none), so no group comes or goes.
    whole: bool,
}

/// What a group brought.
#[derive(Clone)]
pub(super) struct Group {
    /// Its chunks on the map (ascending), and the lakes in them.
    chunks: Vec<Arc<Chunk>>,
    lakes: Vec<(u32, Arc<water::LakeChunk>)>,
    /// Its chunks' blocks of the road grid (from the roads and corners its file says reach
    /// into them).
    grid: ribbons::Blocks,
    items: Items,
    /// The map's revision it came at (`Boxed::current`).
    came: u64,
}

/// A group's obstacles (`obstacles::each`, `Terrain::group_boxes`) in a tile of their own,
/// whether some were left out for ground that wasn't here (then made again once a group
/// beside it comes), and the map's revision they were made at.
#[derive(Clone)]
pub(super) struct Boxed {
    tile: Arc<Tile>,
    partial: bool,
    made: u64,
}

/// Area things, each with its place in the whole map's list. Cross references (a
/// building's shape, a shape's building, a drive's house) are by those places, and a
/// group carries what its things refer to.
#[derive(Default, Clone)]
pub(super) struct Items {
    buildings: Vec<(u32, Building)>,
    shapes: Vec<(u32, Shape)>,
    fences: Vec<(u32, crate::fences::Fence)>,
    plants: Vec<(u32, Plant)>,
    things: Vec<(u32, crate::things::Thing)>,
    lanterns: Vec<(u32, crate::lanterns::Lantern)>,
    drives: Vec<(u32, Drive)>,
    gates: Vec<(u32, Vec2)>,
}

/// The parts of `Terrain::gather_lists`.
const LIST_PARTS: usize = 7;

/// The houses and their shapes put together (each list's places on the whole map and
/// items), waiting for their drives (`Terrain::gather_list`).
#[derive(Default)]
struct Gathering {
    buildings: Option<(Vec<u32>, Vec<Building>)>,
    shapes: Option<(Vec<u32>, Vec<Shape>)>,
}

impl Streamed {
    pub(super) fn step(&self, index: usize) -> usize {
        usize::from(self.steps[index])
    }

    pub(super) fn edge_low(&self) -> f32 {
        self.edge_low
    }

    pub(super) fn barricades(&self) -> Option<&[crate::events::barriers::Barrier]> {
        Some(&self.barricades)
    }
}

impl Terrain {
    /// Item `k` of `list`'s place in the whole map's list (on a whole map, `k`): what's
    /// hashed by its place (a plant's looks) hashes by this.
    #[inline]
    pub fn id(&self, list: List, k: usize) -> usize {
        match &self.stream {
            None => k,
            Some(stream) => stream.ids[list as usize][k] as usize,
        }
    }

    /// The place among the terrain's `list` of the item at place `id` in the whole map's
    /// (`id`'s inverse), if it's here.
    pub fn place_of(&self, list: List, id: usize) -> Option<usize> {
        match &self.stream {
            None => Some(id),
            Some(stream) => stream.ids[list as usize].binary_search(&(id as u32)).ok(),
        }
    }

    /// Road `r`'s points' box (its lowest and highest corner) on a streamed map, whose
    /// roads are the whole map's: what looks at a window of the map passes those far off
    /// by. (`None` on a whole map.)
    #[inline]
    pub fn road_bounds(&self, r: usize) -> Option<(Vec2, Vec2)> {
        self.stream
            .as_ref()
            .and_then(|s| s.road_bounds.get(r).copied())
    }

    /// The same streamed map, its groups coming and going from now on without obstacles
    /// (a map only drawn from: the web's Worker building chunk meshes, `scenery`).
    pub fn drawn_only(mut self) -> Self {
        if let Some(stream) = &mut self.stream {
            Arc::make_mut(stream).solid = false;
            self.obstacles = Default::default();
        }
        self
    }

    /// Whether this map streams: made from a layer (`from_layer`), its groups coming and
    /// going as they're fetched, only some of its chunks here (maybe none yet). A map read
    /// whole (`Terrain::parse`) has every group here for good.
    pub fn is_streamed(&self) -> bool {
        self.overview().is_some()
    }

    /// A streamed map's whole-map facts for the game (its layer's: `Overview`); `None` on
    /// a map read whole, whose consumers work them out from it.
    pub fn overview(&self) -> Option<&Overview> {
        self.stream.as_ref().and_then(|s| s.overview.as_deref())
    }

    /// How often groups came or went on a streamed map (0 on a whole map, which never
    /// changes so): what's made of the chunks here follows it, adding what the groups
    /// that came bring and taking away what those that went had (`Following`).
    pub fn revision(&self) -> u64 {
        self.stream.as_ref().map_or(0, |s| s.revision)
    }

    /// The groups along x and z (over the rectangle round the map).
    pub fn group_count(&self) -> UVec2 {
        let size = |chunks: usize| chunks.div_ceil(GROUP) as u32;
        UVec2::new(size(self.chunks_x()), size(self.chunks_z()))
    }

    /// The group chunk `index` (of the rectangle) is in.
    pub fn group_of_chunk(&self, index: usize) -> UVec2 {
        let w = self.chunks_x();
        UVec2::new((index % w / GROUP) as u32, (index / w / GROUP) as u32)
    }

    /// Group `g`'s chunks on the map (ascending).
    pub fn group_chunks(&self, g: UVec2) -> Vec<usize> {
        let (w, h) = (self.chunks_x(), self.chunks_z());
        let (x0, z0) = (g.x as usize * GROUP, g.y as usize * GROUP);
        (z0..(z0 + GROUP).min(h))
            .flat_map(|cz| (x0..(x0 + GROUP).min(w)).map(move |cx| cz * w + cx))
            .filter(|&i| self.has_chunk(i))
            .collect()
    }

    /// Every group with a chunk on the map.
    pub fn groups(&self) -> Vec<UVec2> {
        let n = self.group_count();
        (0..n.y)
            .flat_map(|z| (0..n.x).map(move |x| UVec2::new(x, z)))
            .filter(|&g| !self.group_chunks(g).is_empty())
            .collect()
    }

    /// The groups here (all of them on a whole map).
    pub fn groups_here(&self) -> Vec<UVec2> {
        self.each_group_here().collect()
    }

    /// The same one by one (gathered only on a whole map).
    pub fn each_group_here(&self) -> impl Iterator<Item = UVec2> + '_ {
        let whole = self.stream.is_none().then(|| self.groups());
        let streamed = (self.stream.iter()).flat_map(|stream| {
            (stream.groups.keys()).map(|&k| {
                let k = k as usize;
                UVec2::new((k % stream.groups_x) as u32, (k / stream.groups_x) as u32)
            })
        });
        whole.into_iter().flatten().chain(streamed)
    }

    /// The groups with chunks on the map within `radius` of `p` (the ground drawn there
    /// past the map's edge counts: the nearest chunk's).
    #[cfg(test)]
    pub fn groups_near(&self, p: Vec2, radius: f32) -> Vec<UVec2> {
        self.groups_in(p - radius, p + radius)
    }

    /// The groups with chunks on the map within `radius` of `p` (as `groups_in`) into `out`,
    /// in place of what was in it (its room kept).
    pub fn groups_near_into(&self, p: Vec2, radius: f32, out: &mut Vec<UVec2>) {
        self.groups_in_into(p - radius, p + radius, out);
    }

    /// The groups with chunks on the map between `lo` and `hi` (the ground drawn there
    /// past the map's edge counts: the nearest chunk's).
    pub fn groups_in(&self, lo: Vec2, hi: Vec2) -> Vec<UVec2> {
        let mut out = Vec::new();
        self.groups_in_into(lo, hi, &mut out);
        out
    }

    /// `groups_in`'s groups into `out`, in place of what was in it (its room kept).
    pub fn groups_in_into(&self, lo: Vec2, hi: Vec2, out: &mut Vec<UVec2>) {
        let (a, b) = (self.layout.chunk_of(lo), self.layout.chunk_of(hi));
        let (w, h) = (self.chunks_x() as i32, self.chunks_z() as i32);
        out.clear();
        for cz in a.y.clamp(0, h - 1)..=b.y.clamp(0, h - 1) {
            for cx in a.x.clamp(0, w - 1)..=b.x.clamp(0, w - 1) {
                let index = cz as usize * w as usize + cx as usize;
                let on = match &self.stream {
                    Some(stream) => stream.nearest[index] as usize,
                    None if self.has_chunk(index) => index,
                    None => continue,
                };
                out.push(self.group_of_chunk(on));
            }
        }
        out.sort_unstable_by_key(|g| (g.y, g.x));
        out.dedup();
    }

    /// Whether what lies between `lo` and `hi` reaches within `MARGIN` of group `g`'s
    /// chunks (beyond the map's edge: of the chunks its ground is drawn from), as `split`
    /// finds which groups carry a thing.
    pub fn reaches_group(&self, lo: Vec2, hi: Vec2, g: UVec2) -> bool {
        let (a, b) = (
            self.layout.chunk_of(lo - MARGIN),
            self.layout.chunk_of(hi + MARGIN),
        );
        let (w, h) = (self.chunks_x() as i32, self.chunks_z() as i32);
        let nearest = |index: usize| match &self.stream {
            Some(stream) => stream.nearest[index] as usize,
            None => self.chunk(index).map_or(index, |c| c.index),
        };
        (a.y.clamp(0, h - 1)..=b.y.clamp(0, h - 1)).any(|cz| {
            (a.x.clamp(0, w - 1)..=b.x.clamp(0, w - 1))
                .any(|cx| self.group_of_chunk(nearest(cz as usize * w as usize + cx as usize)) == g)
        })
    }

    /// Whether everything within `radius` of `p` answers as on the whole map: the ground,
    /// the roads, the water and the obstacles (a car there steps as the server's). Always
    /// on a whole map; on a streamed one when every group within `radius` and the farthest
    /// any area thing's ground reaches (`reach`) is here, with its collision boxes made
    /// with those groups here (`boxes_current` among them: a group's boxes left partial
    /// for one farther off that came since miss nothing within `radius`, as what they
    /// left out stands on that one's ground).
    pub fn settled(&self, p: Vec2, radius: f32) -> bool {
        thread_local! {
            /// The groups to settle, kept for the next ask (their room reused).
            static GROUPS: std::cell::Cell<Vec<UVec2>> = std::cell::Cell::default();
        }
        let mut groups = GROUPS.take();
        self.groups_to_settle_into(p, radius, &mut groups);
        let settled = (groups.iter()).all(|&g| self.group_here(g) && self.boxes_among(g, &groups));
        GROUPS.set(groups);
        settled
    }

    /// Whether the ground within `radius` of `p` is here, as `settled` but for the
    /// collision boxes (what's only drawn there).
    pub fn ground_settled(&self, p: Vec2, radius: f32) -> bool {
        self.groups_to_settle(p, radius)
            .iter()
            .all(|&g| self.group_here(g))
    }

    /// Whether group `g`'s collision boxes are here as the groups here would make them:
    /// made, and not left partial for a group beside it that came since (then they're made
    /// again). Always on a whole map and on one only drawn.
    pub fn boxes_current(&self, g: UVec2) -> bool {
        self.boxes_among(g, &[])
    }

    /// The same, but for groups beside it that came since its boxes were made outside
    /// `among` (if not empty).
    fn boxes_among(&self, g: UVec2, among: &[UVec2]) -> bool {
        let Some(stream) = &self.stream else {
            return true;
        };
        if !stream.solid {
            return true;
        }
        let gx = stream.groups_x as u32;
        let Some(boxed) = stream.boxes.get(&(g.y * gx + g.x)) else {
            return false;
        };
        !boxed.partial
            || !(g.y.saturating_sub(1)..=g.y + 1).any(|z| {
                (g.x.saturating_sub(1)..=g.x + 1).any(|x| {
                    (stream.groups.get(&(z * gx + x))).is_some_and(|n| n.came > boxed.made)
                        && (among.is_empty() || among.contains(&UVec2::new(x, z)))
                })
            })
    }

    /// The groups whose collision boxes are here (current or not), one by one (gathered only
    /// on a whole map).
    pub fn each_group_boxed(&self) -> impl Iterator<Item = UVec2> + '_ {
        let whole = self.stream.is_none().then(|| self.groups());
        let streamed = (self.stream.iter()).flat_map(|stream| {
            (stream.boxes.keys()).map(|&k| {
                let k = k as usize;
                UVec2::new((k % stream.groups_x) as u32, (k / stream.groups_x) as u32)
            })
        });
        whole.into_iter().flatten().chain(streamed)
    }

    /// Group `g`'s collision boxes as the groups here make them (`obstacles::each`), in a
    /// tile, and whether some were left out for ground that isn't here: what the chunks'
    /// builder makes for the game (`scenery::worker`). `None` if it isn't here.
    pub fn group_boxes(&self, g: UVec2) -> Option<(Tile, bool)> {
        let stream = self.stream.as_ref()?;
        let index = g.y * stream.groups_x as u32 + g.x;
        if !stream.groups.contains_key(&index) {
            return None;
        }
        let mut making = self.making(index);
        while !making.more(self, f32::INFINITY) {}
        let (tile, complete) = making.done();
        Some((tile, !complete))
    }

    /// Puts group `g`'s collision boxes (`group_boxes`' made at the map's revision `made`)
    /// in, if it's here (then `gather_obstacles` makes them count): whether they went in.
    pub fn put_boxes(&mut self, g: UVec2, tile: Arc<Tile>, partial: bool, made: u64) -> bool {
        let Some(stream) = &mut self.stream else {
            return false;
        };
        let index = g.y * stream.groups_x as u32 + g.x;
        if stream.whole || !stream.solid || !stream.groups.contains_key(&index) {
            return false;
        }
        let boxed = Boxed {
            tile,
            partial,
            made,
        };
        Arc::make_mut(stream).boxes.insert(index, boxed);
        true
    }

    /// Takes group `g`'s collision boxes away (then `gather_obstacles`): whether it had
    /// them. Never on a map read whole.
    pub fn drop_boxes(&mut self, g: UVec2) -> bool {
        let Some(stream) = &mut self.stream else {
            return false;
        };
        let index = g.y * stream.groups_x as u32 + g.x;
        if stream.whole || !stream.boxes.contains_key(&index) {
            return false;
        }
        Arc::make_mut(stream).boxes.remove(&index).is_some()
    }

    /// The collision boxes `other` (this map before its groups changed elsewhere,
    /// `net::map_stream`) has of the groups still here, in place of this one's, gathered.
    pub fn keep_boxes_of(&mut self, other: &Terrain) {
        let (Some(stream), Some(theirs)) = (&mut self.stream, &other.stream) else {
            return;
        };
        if stream.whole || !stream.solid {
            return;
        }
        let stream = Arc::make_mut(stream);
        stream.boxes = (theirs.boxes.iter())
            .filter(|(i, _)| stream.groups.contains_key(i))
            .map(|(i, b)| (*i, b.clone()))
            .collect();
        self.gather_obstacles();
    }

    /// The groups `settled(p, radius)` needs here (none on a whole map).
    pub fn groups_to_settle(&self, p: Vec2, radius: f32) -> Vec<UVec2> {
        let mut out = Vec::new();
        self.groups_to_settle_into(p, radius, &mut out);
        out
    }

    /// `groups_to_settle`'s groups into `out`, in place of what was in it.
    pub fn groups_to_settle_into(&self, p: Vec2, radius: f32, out: &mut Vec<UVec2>) {
        match &self.stream {
            None => out.clear(),
            Some(stream) => {
                let r = radius + stream.reach;
                self.groups_in_into(p - r, p + r, out);
            }
        }
    }

    /// Whether group `g` is here (always on a whole map).
    pub fn group_here(&self, g: UVec2) -> bool {
        match &self.stream {
            None => true,
            Some(stream) => (stream.groups).contains_key(&(g.y * stream.groups_x as u32 + g.x)),
        }
    }

    /// Group `g`'s square (its corners, m), whichever of its chunks are on the map.
    pub fn group_bounds(&self, g: UVec2) -> (Vec2, Vec2) {
        let size = (self.chunk_cells * GROUP) as f32 * self.cell;
        let lo = self.layout.lo + g.as_vec2() * size;
        (lo, lo + size)
    }

    /// Adds a group's file (`Terrain::split`'s) to a streamed map (one already here is
    /// replaced): its chunks, area things, road grid and obstacles. Returns which group it
    /// was. A damaged file (or one of another map) is an error, never a panic, and changes
    /// nothing.
    #[cfg(test)]
    pub fn add_group(&mut self, file: &[u8]) -> Result<UVec2, String> {
        self.add_groups(&[file]).map(|groups| groups[0])
    }

    /// Adds several groups' files at once (as `add_group`, putting things together once):
    /// all of them, or none if one is damaged.
    #[cfg(test)]
    pub fn add_groups(&mut self, files: &[&[u8]]) -> Result<Vec<UVec2>, String> {
        self.change_groups(files, &[])
    }

    /// Takes the groups `evict` away from a streamed map and adds the groups' files `files`
    /// (`Terrain::split`'s; one already here is replaced), putting things together once: all
    /// of it, or nothing if a file is damaged (or one of another map: an error, never a
    /// panic). Returns which groups came. (The game calls `stream::change_groups`,
    /// which puts the parked cars back too.) The same as `Changing`'s steps one after
    /// another.
    pub fn change_groups(
        &mut self,
        files: &[&[u8]],
        evict: &[UVec2],
    ) -> Result<Vec<UVec2>, String> {
        let mut changing = Changing::new(evict);
        loop {
            if let Some(done) = changing.step(self, files) {
                return done;
            }
        }
    }

    /// Takes group `g` away from a streamed map (nothing if it isn't here).
    #[cfg(test)]
    pub fn evict_group(&mut self, g: UVec2) {
        let _ = self.change_groups(&[], &[g]);
    }

    /// Puts the chunks and lakes the groups here brought into the terrain, and where each
    /// chunk of the rectangle finds its own.
    fn gather_chunks(&mut self) {
        let stream = self.stream.as_ref().expect("streamed").clone();
        let groups: Vec<&Group> = stream.groups.values().map(|g| &**g).collect();
        // (The groups' chunks are ascending within each, and the groups in the order of
        // their index, row by row: sorted again across them.)
        let mut chunks: Vec<Arc<Chunk>> = (groups.iter())
            .flat_map(|g| g.chunks.iter().cloned())
            .collect();
        chunks.sort_unstable_by_key(|c| c.index);
        let mut table = vec![HERE_NOT; self.chunk_count()];
        for (slot, chunk) in chunks.iter().enumerate() {
            table[chunk.index] = slot as u32;
        }
        let own = table.clone();
        for (i, place) in table.iter_mut().enumerate() {
            *place = own[stream.nearest[i] as usize];
        }
        self.layout.table = table;
        let mut lakes: Vec<Option<Arc<water::LakeChunk>>> = vec![None; self.chunk_count()];
        for (index, lake) in groups.iter().flat_map(|g| &g.lakes) {
            lakes[*index as usize] = Some(lake.clone());
        }
        self.chunks = Arc::new(chunks);
        self.lakes = Arc::new(lakes);
    }

    /// Puts the groups' area things together into the terrain's lists (each item once, in
    /// the whole map's order, cross references as places in them), and the drives' grid:
    /// all of them (`gather_list`'s parts one after another).
    fn gather_lists(&mut self) {
        let mut gathering = Gathering::default();
        for part in 0..LIST_PARTS {
            self.gather_list(part, &mut gathering);
        }
    }

    /// One part of `gather_lists` (of `LIST_PARTS`, in order): the houses (0) and their
    /// shapes (1) kept in `gathering` until their drives (2) come, then the three with
    /// their cross references made places here; the fences (3), plants (4), things (5),
    /// lanterns and gates (6).
    fn gather_list(&mut self, part: usize, gathering: &mut Gathering) {
        let stream = self.stream.as_ref().expect("streamed").clone();
        let groups: Vec<&Group> = stream.groups.values().map(|g| &**g).collect();
        // Each list, every item once.
        fn union<'a, T: Clone + 'a>(
            lists: impl Iterator<Item = &'a Vec<(u32, T)>>,
        ) -> (Vec<u32>, Vec<T>) {
            let mut all: Vec<&(u32, T)> = lists.flatten().collect();
            // (Stable: of repeats, the first group's.)
            all.sort_by_key(|(id, _)| *id);
            all.dedup_by_key(|(id, _)| *id);
            all.into_iter().map(|(id, t)| (*id, t.clone())).unzip()
        }
        let mut ids: Vec<(List, Vec<u32>)> = Vec::new();
        match part {
            0 => gathering.buildings = Some(union(groups.iter().map(|g| &g.items.buildings))),
            1 => gathering.shapes = Some(union(groups.iter().map(|g| &g.items.shapes))),
            2 => {
                let (building_ids, mut buildings) =
                    gathering.buildings.take().expect("the houses first");
                let (shape_ids, mut shapes) = gathering.shapes.take().expect("the shapes first");
                let (drive_ids, mut drives) = union(groups.iter().map(|g| &g.items.drives));
                // Cross references from places on the whole map to places here (a group
                // carries what its things refer to, so each is here).
                let local =
                    |ids: &[u32], id: usize| ids.binary_search(&(id as u32)).unwrap_or_else(|k| k);
                for building in &mut buildings {
                    building.shape = building.shape.map(|s| local(&shape_ids, s as usize) as u32);
                }
                for shape in &mut shapes {
                    shape.building = local(&building_ids, shape.building);
                }
                for drive in &mut drives {
                    drive.house = local(&building_ids, drive.house);
                }
                self.drive_grid =
                    lots::LotGrid::of_bounds(drives.iter().map(|d| d.area.bounds()), &self.layout);
                self.buildings = buildings.into();
                self.shapes = Arc::new(shapes);
                self.drives = drives.into();
                ids.push((List::Buildings, building_ids));
                ids.push((List::Shapes, shape_ids));
                ids.push((List::Drives, drive_ids));
            }
            3 => {
                let (fence_ids, fences) = union(groups.iter().map(|g| &g.items.fences));
                self.fences = fences.into();
                ids.push((List::Fences, fence_ids));
            }
            4 => {
                let (plant_ids, plants) = union(groups.iter().map(|g| &g.items.plants));
                self.plants = plants.into();
                ids.push((List::Plants, plant_ids));
            }
            5 => {
                let (thing_ids, things) = union(groups.iter().map(|g| &g.items.things));
                self.things = things.into();
                ids.push((List::Things, thing_ids));
            }
            _ => {
                let (lantern_ids, lanterns) = union(groups.iter().map(|g| &g.items.lanterns));
                let (gate_ids, gates) = union(groups.iter().map(|g| &g.items.gates));
                self.lanterns = lanterns.into();
                self.gates = gates.into();
                ids.push((List::Lanterns, lantern_ids));
                ids.push((List::Gates, gate_ids));
            }
        }
        drop(groups);
        drop(stream);
        let stream = Arc::make_mut(self.stream.as_mut().expect("streamed"));
        for (list, ids) in ids {
            stream.ids[list as usize] = ids;
        }
    }

    /// Group `g`'s chunks' blocks of the road grid, from the roads and corners reaching
    /// into them (`roads`, ascending, corners numbered after the roads).
    fn group_blocks(&self, roads: &[u32], g: UVec2) -> ribbons::Blocks {
        let split = roads.partition_point(|&r| (r as usize) < self.roads.len());
        let corners: Vec<u32> = (roads[split..].iter())
            .map(|&c| c - self.roads.len() as u32)
            .collect();
        ribbons::Blocks::of(
            &self.roads,
            Some(&roads[..split]),
            &self.corners,
            Some(&corners),
            &self.layout,
            |i| self.group_of_chunk(i) == g,
        )
    }

    /// The road grid of the chunks here: the groups' blocks together.
    fn gather_roads(&mut self) {
        let stream = self.stream.as_ref().expect("streamed");
        let parts: Vec<&ribbons::Blocks> = stream.groups.values().map(|g| &g.grid).collect();
        self.road_grid = Arc::new(RoadGrid::assemble(&self.layout, &parts));
    }

    /// What group `index`'s obstacles are made of (`obstacles::each`), to make a piece at
    /// a time (`Making::more`).
    fn making(&self, index: u32) -> Making {
        let items = &self.stream.as_ref().expect("streamed").groups[&index].items;
        self.making_of(
            index,
            [
                &mut items.buildings.iter().map(|b| b.0),
                &mut items.fences.iter().map(|b| b.0),
                &mut items.lanterns.iter().map(|b| b.0),
                &mut items.things.iter().map(|b| b.0),
            ],
        )
    }

    /// What group `index`'s obstacles are made of, of the buildings, fences, lanterns and
    /// things it carries (their places on the whole map, ascending).
    fn making_of(&self, index: u32, carried: [&mut dyn Iterator<Item = u32>; 4]) -> Making {
        let stream = self.stream.as_ref().expect("streamed");
        let group = &stream.groups[&index];
        let places = |list: List, items: &mut dyn Iterator<Item = u32>| -> Vec<usize> {
            let ids = &stream.ids[list as usize];
            items.filter_map(|id| ids.binary_search(&id).ok()).collect()
        };
        let [buildings, fences, lanterns, things] = carried;
        Making {
            index,
            buildings: places(List::Buildings, buildings),
            fences: places(List::Fences, fences),
            lanterns: places(List::Lanterns, lanterns),
            things: places(List::Things, things),
            chunks: group.chunks.iter().map(|c| c.index).collect(),
            forest: None,
            made_forest: None,
            next: 0,
            boxes: Vec::new(),
            complete: true,
        }
    }

    /// The obstacles of the groups here (their tiles) and the layer's (parapets, piers,
    /// barricades) on the chunks here together: any box there the whole map's, `near`
    /// giving them in the whole map's order, each once.
    pub fn gather_obstacles(&mut self) {
        let Some(stream) = self.stream.as_ref() else {
            return;
        };
        if !stream.solid {
            return;
        }
        let revision = stream.revision;
        let layer = match &stream.layer_tile {
            Some((made, tile)) if *made == revision => tile.clone(),
            _ => {
                // (The layer's that stand on chunks here: those elsewhere would only
                // stretch the grid over the whole map. Made again only when the chunks
                // here change.)
                let mut layer: Vec<(Key, Upright)> = Vec::new();
                crate::obstacles::each(self, &crate::obstacles::Which::Layer, &mut |key, b| {
                    if self.resident(b.center.x, b.center.y) {
                        layer.push((key, b));
                    }
                });
                layer.sort_by_key(|(key, _)| *key);
                let tile = Arc::new(crate::obstacles::tile(layer));
                let stream = Arc::make_mut(self.stream.as_mut().expect("streamed"));
                stream.layer_tile = Some((revision, tile.clone()));
                tile
            }
        };
        let stream = self.stream.as_ref().expect("streamed");
        let mut tiles: Vec<Arc<Tile>> = stream.boxes.values().map(|b| b.tile.clone()).collect();
        tiles.push(layer);
        // (The parked cars stay: `traffic::parked` takes those away whose ground left.)
        self.obstacles = Obstacles::tiled(tiles).keeping_parked(&self.obstacles);
    }
}

/// Groups coming and going on a streamed map a step at a time (`step`), each a small part
/// of `Terrain::change_groups` (which takes them all one after another): inflating a file
/// (a piece of it: `SLICE`), reading it, its blocks of the road grid, putting the chunks
/// together, each list (`gather_list`), the road grid, a group's obstacles (some pieces of
/// them a step: `SLICE`; its forest a few roads at a time), the obstacles together. The
/// game takes a few a frame on every platform and the next frame the rest, on a copy of the
/// map put in place once done (`net::map_stream`). The terrain stepped must be the same one
/// each step, changed by nothing else meanwhile.
pub struct Changing {
    evict: Vec<UVec2>,
    /// Whether it makes the groups' collision boxes (else they're made elsewhere: the
    /// game's, by the chunks' builder near the car, `elsewhere`).
    here: bool,
    stage: Stage,
    /// The groups read so far.
    read: Vec<(u32, Group)>,
    /// The groups that came, and those whose obstacles are made again.
    indices: Vec<u32>,
    again: Vec<u32>,
    /// The obstacles of `again`'s group being made.
    making: Option<Making>,
    /// The file being inflated, or inflated to be read.
    inflating: Option<read::Inflating>,
    inflated: Option<Vec<u8>>,
    /// The roads and corners reaching into the group read last (for its blocks of the
    /// road grid).
    roads: Vec<u32>,
    /// The lists being put together.
    gathering: Gathering,
}

/// A group's obstacles being made, a piece at a time (a house, the trees round its chunks
/// a few roads at a time, a chunk's trees, a fence, the lanterns, the things: a long guard
/// rail samples the ground every two metres).
struct Making {
    index: u32,
    buildings: Vec<usize>,
    fences: Vec<usize>,
    lanterns: Vec<usize>,
    things: Vec<usize>,
    chunks: Vec<usize>,
    /// The trees round its chunks, being made or made (after the buildings).
    forest: Option<crate::trees::MakingForest>,
    made_forest: Option<crate::trees::Forest>,
    /// The next piece (the buildings, the forest, each chunk's trees, the fences, the
    /// lanterns, the things).
    next: usize,
    boxes: Vec<(Key, Upright)>,
    /// Whether none was left out (for ground that isn't here).
    complete: bool,
}

/// How long a step inflating a file or making a group's obstacles goes on (s): it stops
/// after the piece that passes this.
const SLICE: f32 = 0.0005;

impl Making {
    fn pieces(&self) -> usize {
        self.buildings.len() + 1 + self.chunks.len() + self.fences.len() + 2
    }

    /// Makes the next pieces until `slice` seconds have gone (at least one): whether all
    /// are made.
    fn more(&mut self, terrain: &Terrain, slice: f32) -> bool {
        use crate::obstacles::Which;
        let start = bevy::platform::time::Instant::now();
        let (nb, nc, nf) = (self.buildings.len(), self.chunks.len(), self.fences.len());
        let groups_x = terrain.group_count().x;
        while self.next < self.pieces() {
            let k = self.next;
            if k == nb {
                if !self.chunks.is_empty() {
                    let left = slice - start.elapsed().as_secs_f32();
                    let making = (self.forest).get_or_insert_with(|| {
                        crate::obstacles::group_forest(terrain, &self.chunks)
                    });
                    if !making.more(terrain, left) {
                        return false;
                    }
                    self.made_forest = self.forest.take().map(|f| f.done());
                }
                self.next += 1;
                if start.elapsed().as_secs_f32() >= slice {
                    break;
                }
                continue;
            }
            let one = |list: &[usize], i: usize| list[i..=i].to_vec();
            let (buildings, fences, lanterns, things, chunks) = match k {
                _ if k < nb => (one(&self.buildings, k), vec![], vec![], vec![], vec![]),
                _ if k <= nb + nc => (
                    vec![],
                    vec![],
                    vec![],
                    vec![],
                    one(&self.chunks, k - nb - 1),
                ),
                _ if k <= nb + nc + nf => (
                    vec![],
                    one(&self.fences, k - nb - 1 - nc),
                    vec![],
                    vec![],
                    vec![],
                ),
                _ if k == nb + 1 + nc + nf => {
                    (vec![], vec![], self.lanterns.clone(), vec![], vec![])
                }
                _ => (vec![], vec![], vec![], self.things.clone(), vec![]),
            };
            let which = Which::Group {
                group: UVec2::new(self.index % groups_x, self.index / groups_x),
                buildings: &buildings,
                fences: &fences,
                lanterns: &lanterns,
                things: &things,
                chunks: &chunks,
                forest: self.made_forest.as_ref(),
            };
            let boxes = &mut self.boxes;
            self.complete &=
                crate::obstacles::each(terrain, &which, &mut |key, b| boxes.push((key, b)));
            self.next += 1;
            if start.elapsed().as_secs_f32() >= slice {
                break;
            }
        }
        self.next >= self.pieces()
    }

    /// The tile of what was made, and whether none was left out.
    fn done(self) -> (Tile, bool) {
        let (boxes, complete) = self.boxes();
        (crate::obstacles::tile(boxes), complete)
    }

    /// What was made in the order of their keys, and whether none was left out.
    fn boxes(mut self) -> (Vec<(Key, Upright)>, bool) {
        // (The pieces come so but for the kinds' order.)
        self.boxes.sort_by_key(|(key, _)| *key);
        (self.boxes, self.complete)
    }
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Inflate(usize),
    Read(usize),
    Grid(usize),
    Apply,
    Chunks,
    Lists(usize),
    Roads,
    Boxes(usize),
    Obstacles,
}

impl Changing {
    /// To take the groups `evict` away and add the files `step` is given.
    pub fn new(evict: &[UVec2]) -> Self {
        Self {
            evict: evict.to_vec(),
            here: true,
            stage: Stage::Inflate(0),
            read: Vec::new(),
            indices: Vec::new(),
            again: Vec::new(),
            making: None,
            inflating: None,
            inflated: None,
            roads: Vec::new(),
            gathering: Gathering::default(),
        }
    }

    /// The same, the groups' collision boxes made elsewhere (the game's: the chunks'
    /// builder makes those near the car, `net::map_stream`, `Terrain::put_boxes`): those
    /// of groups gone or come again dropped, the rest kept.
    pub fn elsewhere(evict: &[UVec2]) -> Self {
        Self {
            here: false,
            ..Self::new(evict)
        }
    }

    /// The kind of step `step` takes next (to tell its time from others'), and whether
    /// it goes on piece by piece (inflating, a group's obstacles: `step_within`'s slice)
    /// rather than all at once.
    pub fn next_step(&self) -> (&'static str, bool) {
        match self.stage {
            Stage::Inflate(_) => ("inflate", true),
            Stage::Read(_) => ("read", false),
            Stage::Grid(_) => ("grid", false),
            Stage::Apply => ("apply", false),
            Stage::Chunks => ("chunks", false),
            Stage::Lists(0) => ("houses", false),
            Stage::Lists(1) => ("shapes", false),
            Stage::Lists(2) => ("drives", false),
            Stage::Lists(3) => ("fences", false),
            Stage::Lists(4) => ("plants", false),
            Stage::Lists(5) => ("things", false),
            Stage::Lists(_) => ("lanterns", false),
            Stage::Roads => ("roads", false),
            Stage::Boxes(_) => ("boxes", true),
            Stage::Obstacles => ("obstacles", false),
        }
    }

    /// Takes the next step on `terrain` with the files `files` (the same each time): done,
    /// which groups came (or why none: a file damaged, and nothing changed), or not yet.
    pub fn step(
        &mut self,
        terrain: &mut Terrain,
        files: &[&[u8]],
    ) -> Option<Result<Vec<UVec2>, String>> {
        self.step_within(terrain, files, SLICE)
    }

    /// The same, a step that goes on piece by piece (inflating, a group's obstacles)
    /// stopping after the piece that passes `slice` (s) instead of `SLICE`.
    pub fn step_within(
        &mut self,
        terrain: &mut Terrain,
        files: &[&[u8]],
        slice: f32,
    ) -> Option<Result<Vec<UVec2>, String>> {
        let Some(stream) = &terrain.stream else {
            return Some(Err("not a streamed map".into()));
        };
        if stream.whole {
            return Some(Err("a map read whole keeps all its groups".into()));
        }
        let (gx, solid) = (stream.groups_x as u32, stream.solid);
        match self.stage {
            Stage::Inflate(k) => {
                let _span = crate::profile_span!("map: a group inflated");
                let Some(file) = files.get(k) else {
                    self.stage = Stage::Apply;
                    return None;
                };
                let inflating = self.inflating.get_or_insert_with(read::Inflating::new);
                match inflating.more(file, slice) {
                    None => {}
                    Some(Ok(data)) => {
                        self.inflating = None;
                        self.inflated = Some(data);
                        self.stage = Stage::Read(k);
                    }
                    Some(Err(why)) => return Some(Err(why)),
                }
            }
            Stage::Read(k) => {
                let _span = crate::profile_span!("map: a group read");
                let data = self.inflated.take().expect("inflated");
                match read::group_inflated(terrain, stream, data) {
                    Ok((index, group, roads)) => {
                        self.read.push((index, group));
                        self.roads = roads;
                    }
                    Err(why) => return Some(Err(why)),
                }
                self.stage = Stage::Grid(k);
            }
            Stage::Grid(k) => {
                let _span = crate::profile_span!("map: a group's road grid");
                let (index, group) = self.read.last_mut().expect("read");
                let g = UVec2::new(*index % gx, *index / gx);
                group.grid = terrain.group_blocks(&self.roads, g);
                self.stage = if k + 1 < files.len() {
                    Stage::Inflate(k + 1)
                } else {
                    Stage::Apply
                };
            }
            Stage::Apply => {
                let stream = Arc::make_mut(terrain.stream.as_mut().expect("streamed"));
                self.indices = self.read.iter().map(|(index, _)| *index).collect();
                let gone: Vec<u32> = (self.evict.iter())
                    .map(|g| g.y * gx + g.x)
                    .filter(|i| stream.groups.contains_key(i) && !self.indices.contains(i))
                    .collect();
                if self.indices.is_empty() && gone.is_empty() {
                    return Some(Ok(Vec::new()));
                }
                stream.revision += 1;
                for i in &gone {
                    stream.groups.remove(i);
                    stream.boxes.remove(i);
                }
                for (index, mut group) in self.read.drain(..) {
                    group.came = stream.revision;
                    stream.groups.insert(index, Arc::new(group));
                    stream.boxes.remove(&index);
                }
                self.stage = Stage::Chunks;
            }
            Stage::Chunks => {
                let _span = crate::profile_span!("map: the chunks together");
                terrain.gather_chunks();
                self.stage = Stage::Lists(0);
            }
            Stage::Lists(part) => {
                let _span = crate::profile_span!("map: the lists together");
                terrain.gather_list(part, &mut self.gathering);
                self.stage = if part + 1 < LIST_PARTS {
                    Stage::Lists(part + 1)
                } else {
                    Stage::Roads
                };
            }
            Stage::Roads => {
                let _span = crate::profile_span!("map: the road grid together");
                terrain.gather_roads();
                if !solid {
                    return Some(Ok(self.came(gx)));
                }
                if !self.here {
                    self.stage = Stage::Obstacles;
                    return None;
                }
                // Their obstacles, made now that they're here with the rest, and again
                // those of the groups beside them that left some out. (Only those beside:
                // what else needs ground farther off is carried by each group it stands
                // on, and made by the last of them to come.)
                let stream = terrain.stream.as_ref().expect("streamed");
                let indices = &self.indices;
                let beside = |&(&i, b): &(&u32, &Boxed)| {
                    let (x, z) = ((i % gx) as i64, (i / gx) as i64);
                    b.partial
                        && indices.iter().any(|&n| {
                            let (nx, nz) = ((n % gx) as i64, (n / gx) as i64);
                            (x - nx).abs() <= 1 && (z - nz).abs() <= 1
                        })
                };
                let mut again: Vec<u32> = (stream.boxes.iter())
                    .filter(beside)
                    .map(|(&i, _)| i)
                    .collect();
                again.extend(indices);
                again.sort_unstable();
                again.dedup();
                self.again = again;
                self.stage = Stage::Boxes(0);
            }
            Stage::Boxes(k) => {
                if let Some(&index) = self.again.get(k) {
                    let _span = crate::profile_span!("map: a group's obstacles");
                    let making = self.making.get_or_insert_with(|| terrain.making(index));
                    if !making.more(terrain, slice) {
                        return None;
                    }
                    let making = self.making.take().expect("making");
                    let index = making.index;
                    let (tile, complete) = making.done();
                    let stream = Arc::make_mut(terrain.stream.as_mut().expect("streamed"));
                    let boxed = Boxed {
                        tile: Arc::new(tile),
                        partial: !complete,
                        made: stream.revision,
                    };
                    stream.boxes.insert(index, boxed);
                }
                self.stage = if k + 1 < self.again.len() {
                    Stage::Boxes(k + 1)
                } else {
                    Stage::Obstacles
                };
            }
            Stage::Obstacles => {
                let _span = crate::profile_span!("map: the obstacles together");
                terrain.gather_obstacles();
                return Some(Ok(self.came(gx)));
            }
        }
        None
    }

    /// The groups that came.
    fn came(&self, gx: u32) -> Vec<UVec2> {
        (self.indices.iter())
            .map(|&i| UVec2::new(i % gx, i / gx))
            .collect()
    }
}

/// Changes the world's streamed map's groups (`Terrain::change_groups`: `evict` away, the
/// files `add` in) and puts the parked cars back on it at once (`traffic::parked::park`:
/// those whose ground came, none whose ground went), so no frame sees the map without
/// them: what the game calls as groups come and go. Everything else made of the chunks
/// here follows `Terrain::revision` on its own. Returns which groups came.
pub fn change_groups(
    world: &mut bevy::prelude::World,
    add: &[&[u8]],
    evict: &[UVec2],
) -> Result<Vec<UVec2>, String> {
    let came = (world.resource_mut::<Terrain>()).change_groups(add, evict)?;
    groups_changed(world)?;
    Ok(came)
}

/// The same with the world's map already changed (`terrain`, a clone of it with groups
/// changed elsewhere, e.g. on a thread: `net::map_stream`), put in its place.
pub fn put_changed(world: &mut bevy::prelude::World, terrain: Terrain) -> Result<(), String> {
    let old = std::mem::replace(&mut *world.resource_mut::<Terrain>(), terrain);
    {
        let _span = crate::profile_span!("map: the old map dropped");
        drop(old);
    }
    let _span = crate::profile_span!("map: parked cars put back");
    groups_changed(world)
}

/// The parked cars put back on the world's map after its groups changed.
fn groups_changed(world: &mut bevy::prelude::World) -> Result<(), String> {
    use bevy::ecs::system::RunSystemOnce;
    if world.contains_resource::<crate::traffic::parked::ParkedCars>() {
        (world.run_system_once(crate::traffic::parked::park)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Each road's points' box (`Streamed::road_bounds`).
fn road_bounds(roads: &[Road]) -> Arc<Vec<(Vec2, Vec2)>> {
    Arc::new(
        (roads.iter())
            .map(|road| {
                (road.points.iter()).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), &p| {
                    (lo.min(p), hi.max(p))
                })
            })
            .collect(),
    )
}
