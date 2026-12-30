//! A map read whole as a streamed map with every group here (`Terrain::into_groups`): the
//! one form every map the server, the editors and the tests read is in. The whole map is
//! split in memory (what each group carries is what `split` writes into its file: the
//! same `carried`, the same roads in its blocks) and the groups are put together as
//! `Changing` puts groups that came together (the chunks, the road grid, each group's
//! obstacles, the obstacles together), so it answers as the groups read from the split's
//! files, all of them here (`a_map_read_whole_is_its_groups_all_here`). Nothing is
//! encoded or copied: the chunks and lakes are the whole map's own, and so are its lists
//! (every thing here in its place: the groups carry none, so a map read whole keeps all
//! its groups for good); each group's obstacles are made on threads of their own.

use super::*;

impl Terrain {
    /// This whole map (`parse_whole`'s) as a streamed map with every group here, its
    /// obstacles made: no layer's `Overview` (its consumers work it out from the map, as
    /// on any map read whole). A map that can't be in groups (more than a road grid holds,
    /// a chunk's step past a byte, as `split` refuses them) is an error.
    pub(in crate::terrain) fn into_groups(mut self) -> Result<Self, String> {
        let _span = crate::profile_span!("map: read whole into its groups");
        assert!(self.stream.is_none(), "a map already in groups");
        let (carried, reach) = self.carried();
        let count = self.chunk_count();
        let nearest: Vec<u32> = (0..count)
            .map(|i| self.chunk(i).map_or(i, |c| c.index) as u32)
            .collect();
        let steps: Vec<u8> = (nearest.iter())
            .map(|&n| u8::try_from(self.chunk(n as usize).map_or(1, |c| c.step)))
            .collect::<Result<_, _>>()
            .map_err(|_| "a chunk's step past 255")?;
        let size = self.group_count();
        let lists = [
            self.buildings.len(),
            self.shapes.len(),
            self.fences.len(),
            self.plants.len(),
            self.things.len(),
            self.lanterns.len(),
            self.drives.len(),
            self.gates.len(),
        ];
        // Each group: its chunks and lakes (the whole map's), its blocks of the road grid,
        // the things it carries.
        let indices: Vec<u32> = (0..carried.len() as u32)
            .filter(|&k| {
                let g = UVec2::new(k % size.x, k / size.x);
                !self.group_chunks(g).is_empty()
            })
            .collect();
        if indices.len() > ribbons::MOST_PARTS {
            return Err(format!("a map of {} groups of chunks", indices.len()));
        }
        // (On this thread: what's kept is allocated here, not among other threads' leftovers.)
        let made: Vec<Group> = (indices.iter())
            .map(|&index| {
                let g = UVec2::new(index % size.x, index / size.x);
                let chunks = self.group_chunks(g);
                let roads = self.roads_in_blocks(&chunks);
                Group {
                    chunks: (chunks.iter())
                        .map(|&i| self.chunks[self.layout.table[i] as usize].clone())
                        .collect(),
                    lakes: (chunks.iter())
                        .filter_map(|&i| Some((i as u32, self.lakes[i].clone()?)))
                        .collect(),
                    grid: self.group_blocks(&roads, g),
                    items: Items::default(),
                    came: 0,
                }
            })
            .collect();
        let groups: BTreeMap<u32, Arc<Group>> = (indices.iter().copied())
            .zip(made.into_iter().map(Arc::new))
            .collect();
        // (The power lines' supports keep the ground under them already: `parse_whole`.)
        let stream = Streamed {
            groups_x: size.x as usize,
            groups_z: size.y as usize,
            steps,
            nearest,
            edge_low: self.edge_low(),
            reach,
            totals: lists.map(|n| n as u32),
            groups,
            // (Every thing here, in its place.)
            ids: lists.map(|n| (0..n as u32).collect()),
            overview: None,
            revision: 0,
            road_bounds: road_bounds(&self.roads),
            barricades: Arc::new(self.find_barricades()),
            solid: true,
            boxes: BTreeMap::new(),
            layer_tile: None,
            whole: true,
            ways: Default::default(),
        };
        self.obstacles = Default::default();
        self.stream = Some(Arc::new(stream));
        self.gather_chunks();
        self.gather_roads();
        // Each group's obstacles, as `Changing` makes those of the groups that came: their
        // boxes made on threads, each tile made here (so what's kept isn't strewn among
        // the threads' leftovers).
        let terrain = &self;
        let mut tiles: Vec<(Tile, bool)> = Vec::with_capacity(indices.len());
        on_threads(
            indices.len(),
            |k| {
                let lists = &carried[indices[k] as usize];
                let list = |l: List| lists[l as usize].iter().copied();
                let mut making = terrain.making_of(
                    indices[k],
                    [
                        &mut list(List::Buildings),
                        &mut list(List::Fences),
                        &mut list(List::Lanterns),
                        &mut list(List::Things),
                    ],
                );
                while !making.more(terrain, f32::INFINITY) {}
                making.boxes()
            },
            |(boxes, complete)| tiles.push((crate::obstacles::tile(boxes), complete)),
        );
        drop(carried);
        let stream = Arc::make_mut(self.stream.as_mut().expect("streamed"));
        for (index, (tile, complete)) in indices.iter().zip(tiles) {
            let boxed = Boxed {
                tile: Arc::new(tile),
                partial: !complete,
                made: 0,
            };
            stream.boxes.insert(*index, boxed);
        }
        self.gather_obstacles();
        Ok(self)
    }

    /// Which way each cell of `chunk` is worked (`Chunk::ways`; none on a made-up map that isn't
    /// in groups): a streamed map's came with its group, a map read whole works out all of them
    /// when the first is asked for (only its drawing does, so the server never).
    pub(in crate::terrain) fn ways<'a>(&'a self, chunk: &'a Chunk) -> &'a [u8] {
        match &self.stream {
            Some(stream) if stream.whole => {
                let slot = self.layout.table[chunk.index] as usize;
                &stream.ways.get_or_init(|| self.find_ways())[slot]
            }
            _ => &chunk.ways,
        }
    }

    /// Drops a map in groups' ground tint (`drop_tint`): the groups' chunks changed in
    /// place (the terrain's hold on them let go first, so none is copied), then gathered
    /// again.
    pub(in crate::terrain) fn drop_groups_tint(&mut self) {
        self.chunks = Default::default();
        let stream = Arc::make_mut(self.stream.as_mut().expect("streamed"));
        for group in stream.groups.values_mut() {
            for chunk in &mut Arc::make_mut(group).chunks {
                Arc::make_mut(chunk).tint = Vec::new();
            }
        }
        self.gather_chunks();
    }
}

#[cfg(test)]
impl Terrain {
    /// What the groups' obstacles' tiles hold (bytes), their boxes and how many tiles.
    pub(in crate::terrain) fn tiles_memory(&self) -> (usize, usize, usize) {
        let boxes = &self.stream.as_ref().expect("streamed").boxes;
        (
            boxes.values().map(|b| b.tile.memory()).sum(),
            boxes.values().map(|b| b.tile.len()).sum(),
            boxes.len(),
        )
    }

    /// What the lists' places (`Terrain::id`) hold (bytes).
    pub(in crate::terrain) fn ids_memory(&self) -> usize {
        let stream = self.stream.as_ref().expect("streamed");
        stream.ids.iter().map(|ids| ids.capacity() * 4).sum()
    }
}

/// The most threads a map is put together on: each keeps a few MB of what it worked on,
/// so more cost memory for little time.
const THREADS: usize = 4;

/// `f` of 0 … `n` − 1, on up to `THREADS` threads (none where there are none: the web),
/// each handed to `take` on this thread, in order, as it comes (a few ahead at most).
fn on_threads<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync, mut take: impl FnMut(T)) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let threads = threads.min(THREADS).min(n);
    if threads <= 1 {
        (0..n).for_each(|k| take(f(k)));
        return;
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let (send, came) = std::sync::mpsc::sync_channel::<(usize, T)>(threads);
        for _ in 0..threads {
            let (send, next, f) = (send.clone(), &next, &f);
            scope.spawn(move || {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n || send.send((k, f(k))).is_err() {
                        return;
                    }
                }
            });
        }
        drop(send);
        // (In order: those that came early wait.)
        let mut early: BTreeMap<usize, T> = BTreeMap::new();
        let mut due = 0;
        for (k, t) in came {
            early.insert(k, t);
            while let Some(t) = early.remove(&due) {
                take(t);
                due += 1;
            }
        }
        assert_eq!(due, n, "a thread putting the map together failed");
    });
}
