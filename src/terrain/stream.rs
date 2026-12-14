//! A map streamed in groups of chunks (the web game; see "Streaming the map" in
//! `src/editor/CLAUDE.md`): the whole map file split into a whole-map layer and a file per
//! group of `GROUP` × `GROUP` chunks (`Terrain::split`), and a `Terrain` made from the
//! layer with any groups here, added and evicted as the game goes (`Terrain::from_layer`,
//! `add_group`, `evict_group`).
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
use crate::physics::collision::Upright;

mod overview;
mod read;
#[cfg(test)]
pub(crate) mod tests;
mod write;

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
/// says it), in hex.
pub fn folder(fingerprint: u64) -> String {
    format!("{fingerprint:016x}")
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
    /// What the game needs of the whole map beyond the chunks here (the layer's).
    overview: Arc<Overview>,
    /// How often groups came or went (`Terrain::revision`).
    revision: u64,
}

/// What a group brought.
#[derive(Clone)]
pub(super) struct Group {
    /// Its chunks on the map (ascending), and the lakes in them.
    chunks: Vec<Chunk>,
    lakes: Vec<(u32, water::LakeChunk)>,
    /// The roads and corners (corners numbered after the roads, as in the road grid)
    /// reaching into its chunks' blocks of the road grid, ascending.
    roads: Vec<u32>,
    items: Items,
    /// Its obstacles (`obstacles::each`), with their keys, and whether some were left
    /// out for ground that wasn't here (then made again when a group beside it comes).
    boxes: Vec<(Key, Upright)>,
    partial: bool,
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

impl Streamed {
    pub(super) fn step(&self, index: usize) -> usize {
        usize::from(self.steps[index])
    }

    pub(super) fn edge_low(&self) -> f32 {
        self.edge_low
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

    /// Whether this is a streamed map (`stream`): only some of its chunks may be here.
    pub fn is_streamed(&self) -> bool {
        self.stream.is_some()
    }

    /// A streamed map's whole-map facts for the game (its layer's: `Overview`); `None` on
    /// a whole map, whose consumers work them out from it.
    pub fn overview(&self) -> Option<&Overview> {
        self.stream.as_ref().map(|s| &*s.overview)
    }

    /// How often groups came or went on a streamed map (0 on a whole map, which never
    /// changes so): what's made of the chunks here is made again when it changes
    /// (`scenery`'s parts, the parked cars, markers set down where a chunk was missing).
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
        match &self.stream {
            None => self.groups(),
            Some(stream) => (stream.groups.keys())
                .map(|&k| {
                    let k = k as usize;
                    UVec2::new((k % stream.groups_x) as u32, (k / stream.groups_x) as u32)
                })
                .collect(),
        }
    }

    /// The groups with chunks on the map within `radius` of `p` (the ground drawn there
    /// past the map's edge counts: the nearest chunk's).
    pub fn groups_near(&self, p: Vec2, radius: f32) -> Vec<UVec2> {
        let (a, b) = (
            self.layout.chunk_of(p - radius),
            self.layout.chunk_of(p + radius),
        );
        let (w, h) = (self.chunks_x() as i32, self.chunks_z() as i32);
        let mut out = Vec::new();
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
        out
    }

    /// Whether everything within `radius` of `p` answers as on the whole map: the ground,
    /// the roads, the water and the obstacles (a car there steps as the server's). Always
    /// on a whole map; on a streamed one when every group within `radius` and the farthest
    /// any area thing's ground reaches (`reach`) is here.
    pub fn settled(&self, p: Vec2, radius: f32) -> bool {
        self.groups_to_settle(p, radius)
            .iter()
            .all(|&g| self.group_here(g))
    }

    /// The groups `settled(p, radius)` needs here (none on a whole map).
    pub fn groups_to_settle(&self, p: Vec2, radius: f32) -> Vec<UVec2> {
        match &self.stream {
            None => Vec::new(),
            Some(stream) => self.groups_near(p, radius + stream.reach),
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
    pub fn add_group(&mut self, file: &[u8]) -> Result<UVec2, String> {
        self.add_groups(&[file]).map(|groups| groups[0])
    }

    /// Adds several groups' files at once (as `add_group`, putting things together once):
    /// all of them, or none if one is damaged.
    pub fn add_groups(&mut self, files: &[&[u8]]) -> Result<Vec<UVec2>, String> {
        self.change_groups(files, &[])
    }

    /// Takes the groups `evict` away and adds the groups' files `files`, putting things
    /// together once (as `evict_group` and `add_groups`): all of it, or nothing if a file
    /// is damaged. Returns which groups came. (The game calls `stream::change_groups`,
    /// which puts the parked cars back too.)
    pub fn change_groups(
        &mut self,
        files: &[&[u8]],
        evict: &[UVec2],
    ) -> Result<Vec<UVec2>, String> {
        let Some(stream) = &self.stream else {
            return Err("not a streamed map".into());
        };
        let gx = stream.groups_x as u32;
        let read = (files.iter())
            .map(|file| read::group(self, stream, file))
            .collect::<Result<Vec<_>, String>>()?;
        let stream = Arc::make_mut(self.stream.as_mut().expect("streamed"));
        let indices: Vec<u32> = read.iter().map(|(index, _)| *index).collect();
        let gone: Vec<u32> = (evict.iter())
            .map(|g| g.y * gx + g.x)
            .filter(|i| stream.groups.contains_key(i) && !indices.contains(i))
            .collect();
        if indices.is_empty() && gone.is_empty() {
            return Ok(Vec::new());
        }
        stream.revision += 1;
        for i in &gone {
            stream.groups.remove(i);
        }
        for (index, group) in read {
            stream.groups.insert(index, Arc::new(group));
        }
        self.gather();
        // Their obstacles, made now that they're here with the rest, and again those of
        // the groups beside them that left some out. (Only those beside: what else needs
        // ground farther off is carried by each group it stands on, and made by the last
        // of them to come.)
        let stream = self.stream.as_ref().expect("streamed");
        let beside = |&(&i, g): &(&u32, &Arc<Group>)| {
            let (x, z) = ((i % gx) as i64, (i / gx) as i64);
            g.partial
                && indices.iter().any(|&n| {
                    let (nx, nz) = ((n % gx) as i64, (n / gx) as i64);
                    (x - nx).abs() <= 1 && (z - nz).abs() <= 1
                })
        };
        let mut again: Vec<u32> = (stream.groups.iter())
            .filter(beside)
            .map(|(&i, _)| i)
            .collect();
        again.extend(&indices);
        again.sort_unstable();
        again.dedup();
        for index in again {
            let (boxes, complete) = self.group_boxes(index);
            let stream = Arc::make_mut(self.stream.as_mut().expect("streamed"));
            let group = Arc::make_mut(stream.groups.get_mut(&index).expect("here"));
            group.boxes = boxes;
            group.partial = !complete;
        }
        self.gather_obstacles();
        Ok((indices.iter())
            .map(|&i| UVec2::new(i % gx, i / gx))
            .collect())
    }

    /// Takes group `g` away from a streamed map (nothing if it isn't here).
    pub fn evict_group(&mut self, g: UVec2) {
        let _ = self.change_groups(&[], &[g]);
    }

    /// Puts what the groups here brought together into the terrain: the chunks and lakes,
    /// the lists (each item once, in the whole map's order, cross references as places in
    /// them), the road grid and the drives' grid.
    fn gather(&mut self) {
        let stream = self.stream.as_ref().expect("streamed").clone();
        let groups: Vec<&Group> = stream.groups.values().map(|g| &**g).collect();
        // The chunks, and where each chunk of the rectangle finds its own.
        let mut chunks: Vec<Chunk> = groups
            .iter()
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
        let mut lakes: Vec<Option<Box<water::LakeChunk>>> = vec![None; self.chunk_count()];
        for (index, lake) in groups.iter().flat_map(|g| &g.lakes) {
            lakes[*index as usize] = Some(Box::new(lake.clone()));
        }
        self.chunks = Arc::new(chunks);
        self.lakes = Arc::new(lakes);
        // Each list, every item once.
        fn union<T: Clone>(lists: impl Iterator<Item = Vec<(u32, T)>>) -> (Vec<u32>, Vec<T>) {
            let mut all: Vec<(u32, T)> = lists.flatten().collect();
            // (Stable: of repeats, the first group's.)
            all.sort_by_key(|(id, _)| *id);
            all.dedup_by_key(|(id, _)| *id);
            all.into_iter().unzip()
        }
        let (building_ids, mut buildings) = union(groups.iter().map(|g| g.items.buildings.clone()));
        let (shape_ids, mut shapes) = union(groups.iter().map(|g| g.items.shapes.clone()));
        let (fence_ids, fences) = union(groups.iter().map(|g| g.items.fences.clone()));
        let (plant_ids, plants) = union(groups.iter().map(|g| g.items.plants.clone()));
        let (thing_ids, things) = union(groups.iter().map(|g| g.items.things.clone()));
        let (lantern_ids, lanterns) = union(groups.iter().map(|g| g.items.lanterns.clone()));
        let (drive_ids, mut drives) = union(groups.iter().map(|g| g.items.drives.clone()));
        let (gate_ids, gates) = union(groups.iter().map(|g| g.items.gates.clone()));
        // Cross references from places on the whole map to places here (a group carries
        // what its things refer to, so each is here).
        let local = |ids: &[u32], id: usize| ids.binary_search(&(id as u32)).unwrap_or_else(|k| k);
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
        self.fences = fences.into();
        self.plants = plants.into();
        self.things = things.into();
        self.lanterns = lanterns.into();
        self.drives = drives.into();
        self.gates = gates.into();
        // The road grid of the chunks here, from the roads and corners reaching into them.
        let mut reaching: Vec<u32> = groups
            .iter()
            .flat_map(|g| g.roads.iter().copied())
            .collect();
        reaching.sort_unstable();
        reaching.dedup();
        let split = reaching.partition_point(|&r| (r as usize) < self.roads.len());
        let corners: Vec<u32> = reaching[split..]
            .iter()
            .map(|&c| c - self.roads.len() as u32)
            .collect();
        self.road_grid = Arc::new(RoadGrid::of(
            &self.roads,
            Some(&reaching[..split]),
            &self.corners,
            Some(&corners),
            &self.layout,
            |i| own[i] != HERE_NOT,
        ));
        let stream = Arc::make_mut(self.stream.as_mut().expect("streamed"));
        stream.ids = [
            building_ids,
            shape_ids,
            fence_ids,
            plant_ids,
            thing_ids,
            lantern_ids,
            drive_ids,
            gate_ids,
        ];
    }

    /// The obstacles a group here makes (`obstacles::each`), with their keys.
    fn group_boxes(&self, index: u32) -> (Vec<(Key, Upright)>, bool) {
        let stream = self.stream.as_ref().expect("streamed");
        let group = &stream.groups[&index];
        let places = |list: List, items: &mut dyn Iterator<Item = u32>| -> Vec<usize> {
            let ids = &stream.ids[list as usize];
            items.filter_map(|id| ids.binary_search(&id).ok()).collect()
        };
        let items = &group.items;
        let buildings = places(List::Buildings, &mut items.buildings.iter().map(|b| b.0));
        let fences = places(List::Fences, &mut items.fences.iter().map(|b| b.0));
        let lanterns = places(List::Lanterns, &mut items.lanterns.iter().map(|b| b.0));
        let things = places(List::Things, &mut items.things.iter().map(|b| b.0));
        let chunks: Vec<usize> = group.chunks.iter().map(|c| c.index).collect();
        let which = crate::obstacles::Which::Group {
            buildings: &buildings,
            fences: &fences,
            lanterns: &lanterns,
            things: &things,
            chunks: &chunks,
        };
        let mut boxes = Vec::new();
        let complete = crate::obstacles::each(self, &which, &mut |key, b| boxes.push((key, b)));
        (boxes, complete)
    }

    /// The obstacles of the groups here and the layer's (parapets, piers, barricades) on
    /// the chunks here together, in the whole map's order, each once.
    fn gather_obstacles(&mut self) {
        let stream = self.stream.as_ref().expect("streamed");
        let mut boxes: Vec<(Key, Upright)> = stream
            .groups
            .values()
            .flat_map(|g| g.boxes.iter().copied())
            .collect();
        // (The layer's that stand on chunks here: those elsewhere would only stretch the
        // grid over the whole map.)
        crate::obstacles::each(self, &crate::obstacles::Which::Layer, &mut |key, b| {
            if self.resident(b.center.x, b.center.y) {
                boxes.push((key, b));
            }
        });
        boxes.sort_by_key(|(key, _)| *key);
        boxes.dedup_by_key(|(key, _)| *key);
        // (The parked cars stay: `traffic::parked` takes those away whose ground left.)
        self.obstacles = crate::obstacles::grid(boxes.into_iter().map(|(_, b)| b).collect())
            .keeping_parked(&self.obstacles);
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
    world.insert_resource(terrain);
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
