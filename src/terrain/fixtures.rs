//! Terrains made up rather than read: the flat ground and the empty map the game itself
//! falls back on (`Terrain::flat`, `Terrain::empty`), and the tests' grounds (a road, a
//! sidewalk, a meadow, a slope, a stream, a tiny map file, a map with chunks masked out).

use super::*;

impl Terrain {
    /// Where Baunach's bridge over its river is (Bahnhofstraße).
    #[cfg(test)]
    pub(crate) fn baunach_bridge(&self) -> Vec2 {
        let frame = self.frame.expect("Gerach has its frame");
        let (x, z) = frame.to_local(49.98847, 10.85255);
        Vec2::new(x as f32, z as f32)
    }

    /// `baked` with Baunach's bridge and the short roads on to it from either side one lane
    /// wide, as they really are (the map's have two: the user's decision): the narrow part
    /// with a wider road on both sides that traffic's tests use.
    #[cfg(test)]
    pub(crate) fn baked_with_narrow_bridge() -> Self {
        let mut terrain = Self::baked();
        let spot = terrain.baunach_bridge();
        let bridge = (terrain.roads.iter())
            .position(|r| {
                r.for_cars() && r.bridge && r.points.iter().any(|p| p.distance(spot) < 5.0)
            })
            .expect("the bridge");
        let [Some((before, _)), Some((after, _))] = terrain.roads[bridge].runs_into else {
            panic!("roads on to the bridge");
        };
        for r in [before, bridge, after] {
            let road = &mut terrain.roads[r];
            assert_eq!((road.width, road.lanes), (6.5, 2), "two lanes on the map");
            (road.width, road.lanes) = (3.5, 1);
            road.ends = [(3.5, 0.0); 2];
        }
        terrain
    }

    /// A flat, empty square 1 km across at height 0, paved all over, for driving tests.
    pub fn flat() -> Self {
        let (cells, chunk_cells) = (256, 32);
        let per_side = cells / chunk_cells;
        let count = per_side * per_side;
        let lo = Vec2::splat(cells as f32 * -2.0);
        let layout = Layout::new(lo, 4.0, chunk_cells, per_side, per_side, &vec![true; count]);
        Self {
            cells_x: cells,
            cells_z: cells,
            cell: 4.0,
            chunk_cells,
            road_grid: std::sync::Arc::new(RoadGrid::new(&[], &[], &layout)),
            layout,
            first: IVec2::ZERO,
            chunks: (0..count)
                .map(|index| {
                    std::sync::Arc::new(Chunk {
                        index,
                        step: chunk_cells,
                        classes: vec![PAVED],
                        heights: Heights::Full(vec![0.0; (chunk_cells + 1) * (chunk_cells + 1)]),
                        splits: Vec::new(),
                        tint: Default::default(),
                        village: Default::default(),
                        borders: Vec::new(),
                        edgings: Vec::new(),
                        ways: Vec::new(),
                    })
                })
                .collect::<Vec<_>>()
                .into(),
            base: 0.0,
            frame: None,
            roads: Default::default(),
            corners: Default::default(),
            lots: Default::default(),
            lot_grid: Default::default(),
            drives: Default::default(),
            drive_grid: Default::default(),
            patches: Default::default(),
            patch_grid: Default::default(),
            gates: Default::default(),
            things: Default::default(),
            lanterns: Default::default(),
            power: Default::default(),
            boards: Default::default(),
            rail_lines: Default::default(),
            plants: Default::default(),
            junction_lines: Default::default(),
            signals: Default::default(),
            zebras: Default::default(),
            lakes: vec![None; count].into(),
            buildings: Default::default(),
            shapes: Default::default(),
            fences: Default::default(),
            obstacles: Obstacles::default(),
            fingerprint: 0,
            stream: None,
        }
    }

    /// This map read whole (`parse_whole`, e.g. `Terrain::baked_whole`) with only the
    /// chunks `keep` says are on it (by chunk of the rectangle, (0, 0) at its lower
    /// corner), read into its groups as `parse` does: for tests of maps of any shape.
    /// Everything else (roads, houses, plants) stays as it is, as if the bake had left it
    /// in.
    #[cfg(test)]
    pub fn masked(&self, keep: impl Fn(IVec2) -> bool) -> Self {
        assert!(self.stream.is_none(), "a map read whole is masked");
        let (w, h) = (self.layout.chunks_x, self.layout.chunks_z);
        let inside: Vec<bool> = (0..w * h)
            .map(|i| {
                let c = IVec2::new((i % w) as i32, (i / w) as i32);
                self.layout.has_index(i) && keep(c)
            })
            .collect();
        let layout = Layout::new(self.layout.lo, self.cell, self.chunk_cells, w, h, &inside);
        let mut terrain = self.clone();
        terrain.chunks_mut().retain(|c| inside[c.index]);
        for (i, lake) in std::sync::Arc::make_mut(&mut terrain.lakes)
            .iter_mut()
            .enumerate()
        {
            if !inside[i] {
                *lake = None;
            }
        }
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &terrain.corners, &layout));
        terrain.layout = layout;
        terrain.into_groups().expect("a masked map in groups")
    }

    /// A baked file of a tiny map (for tests of sending maps): 256 m square, flat at height 0
    /// and paved, with a straight asphalt road 6 m wide along z through the middle;
    /// `variant` changes its height (and so its fingerprint).
    #[cfg(test)]
    pub fn tiny_file(variant: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let (cells, chunk_cells) = (64u32, 32u32);
        out.extend_from_slice(b"CSTR");
        out.extend_from_slice(&format::VERSION.to_le_bytes());
        out.extend_from_slice(&4f32.to_le_bytes());
        out.extend_from_slice(&chunk_cells.to_le_bytes());
        out.extend_from_slice(&f32::from(variant).to_le_bytes());
        out.extend_from_slice(&50.0f64.to_le_bytes());
        out.extend_from_slice(&10.8f64.to_le_bytes());
        out.push(32);
        // The grid's origin a half map from the centre, the rectangle its first two by
        // two chunks, all on the map.
        let half = -(cells as i32) / 2;
        for v in [half, half, 0, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for n in [cells / chunk_cells; 2] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.push(0b1111);
        for _ in 0..(cells / chunk_cells).pow(2) {
            // One step across the chunk: 2 × 2 heights (low bytes, high bytes), one class.
            out.push(chunk_cells as u8);
            out.extend_from_slice(&[0; 8]);
            out.push(PAVED);
        }
        out.extend_from_slice(&1u32.to_le_bytes());
        // Asphalt, no flags, a primary road both ways, lanes untagged, no cycle lanes.
        out.extend_from_slice(&[0, 0, 2, 0, 0, 0]);
        for f in [6.0f32, 0.025, 0.0, 6.0, 0.0, 6.0, 0.0] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        // No lanes tagged either way, neither end runs into a road.
        out.extend_from_slice(&[0, 0]);
        for _ in 0..2 {
            out.extend_from_slice(&u32::MAX.to_le_bytes());
            out.push(0);
        }
        out.extend_from_slice(&3u32.to_le_bytes());
        for v in [0i32, 10_000, 100] {
            out.extend_from_slice(&(v as u32).to_le_bytes());
        }
        for _ in 0..2 {
            for v in [0i16, -10_000, 0] {
                out.extend_from_slice(&(v as u16).to_le_bytes());
            }
        }
        // Lying plainly: no cross slope, all its crown, its full share; at its ends' nodes.
        for _ in 0..3 {
            out.extend_from_slice(&[0, 0, 255, 255]);
        }
        out.extend_from_slice(&[0; 8]);
        // No features, junction lines, zebras, buildings, fences, corners, plants, lakes,
        // parking lots, railway lines, drives, gates, things in gardens, lanterns, power
        // lines' supports or spans, patches, roofs with solar panels, plants' and fences'
        // widths, buildings' shapes; no tint (a brightness and a greenness per chunk); no
        // chunk with a layer of the villages' ground (a byte each), no edgings, borders'
        // lines, place-name signs, roofs of the survey, shops or parts that are.
        out.extend_from_slice(&[0; 84]);
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&[0; 4 + 6 * 4]);
        miniz_oxide::deflate::compress_to_vec_zlib(&out, 6)
    }

    /// What the game starts on until it's on the server's map: `flat` under grass, no
    /// roads, no fingerprint (a server's is never 0, so it always says which it has).
    pub fn empty() -> Self {
        let mut terrain = Self::flat();
        for chunk in terrain.chunks_mut() {
            std::sync::Arc::make_mut(chunk).classes = vec![MEADOW];
        }
        terrain
    }

    /// `flat`, with a straight asphalt road 6 m wide along z through the middle, as uneven
    /// as `roughness` says (see `Road::roughness`).
    #[cfg(test)]
    pub fn flat_road(roughness: f32) -> Self {
        let mut terrain = Self::flat();
        let points: Vec<Vec2> = (0..=900)
            .map(|i| Vec2::new(0.0, 450.0 - i as f32))
            .collect();
        let along: Vec<f32> = (0..=900).map(|i| i as f32).collect();
        terrain.roads.push(Road {
            kind: RoadKind::Asphalt,
            class: RoadClass::Secondary,
            lanes: 0,
            oneway: 0,
            width: 6.0,
            bridge: false,
            path: false,
            raised: false,
            kerbed: false,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            aisle: false,
            cycle: Default::default(),
            ends: [(6.0, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            joins: [None; 2],
            joints: [None; 2],
            meets: Vec::new(),
            crown: 0.025,
            heights: vec![0.1; points.len()],
            points,
            lies: Road::lying_plain(&along),
            along,
            roughness,
            waves: Waves::new(roughness, 1),
            features: Vec::new(),
            in_lots: Vec::new(),
        });
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &[], &terrain.layout));
        terrain
    }

    /// With one more road on the ground through `points` (asphalt, 10 cm high, crowned,
    /// smooth), of `class`, `lanes` and `oneway`: for tests of what follows a road's class.
    #[cfg(test)]
    pub fn with_road(
        mut self,
        points: Vec<Vec2>,
        width: f32,
        class: RoadClass,
        (lanes, oneway): (u8, i8),
    ) -> Self {
        let mut along = vec![0.0];
        for pair in points.windows(2) {
            along.push(along[along.len() - 1] + pair[0].distance(pair[1]));
        }
        self.roads.push(Road {
            kind: RoadKind::Asphalt,
            class,
            lanes,
            oneway,
            width,
            bridge: false,
            path: false,
            raised: false,
            kerbed: false,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            aisle: false,
            cycle: Default::default(),
            ends: [(width, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            joins: [None; 2],
            joints: [None; 2],
            meets: Vec::new(),
            crown: 0.025,
            heights: vec![0.1; points.len()],
            points,
            lies: Road::lying_plain(&along),
            along,
            roughness: 0.0,
            waves: Waves::new(0.0, 1),
            features: Vec::new(),
            in_lots: Vec::new(),
        });
        join_ends(&mut self.roads);
        find_meetings(&mut self.roads);
        self.road_grid = std::sync::Arc::new(RoadGrid::new(&self.roads, &[], &self.layout));
        self
    }

    /// `flat_road` (smooth) with a sidewalk 3 m wide along its right edge (x 3 to 6),
    /// 10 cm over the road's edge, its kerb bevelled as baked ones are: `roads[1]`.
    #[cfg(test)]
    pub fn flat_road_with_sidewalk() -> Self {
        let mut terrain = Self::flat_road(0.0);
        let road = terrain.roads[0].clone();
        let edge = road.heights[0] - road.crown * road.width / 2.0;
        terrain.roads.push(Road {
            kind: RoadKind::Slabs,
            class: RoadClass::Other,
            width: 3.0,
            path: true,
            raised: true,
            kerbed: true,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            aisle: false,
            cycle: Default::default(),
            ends: [(3.0, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            crown: 0.0,
            heights: vec![edge + 0.1; road.points.len()],
            points: road.points.iter().map(|p| *p + Vec2::X * 4.5).collect(),
            roughness: 0.0,
            waves: Waves::new(0.0, 2),
            ..road
        });
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &[], &terrain.layout));
        terrain
    }

    /// `flat` covered in meadow (grass grips under half as well as asphalt), with a road 6
    /// m wide along z through the middle level with it: a car straddling an edge has split
    /// grip.
    #[cfg(test)]
    pub fn flat_meadow() -> Self {
        let mut terrain = Self::flat_road(0.0);
        for chunk in terrain.chunks_mut() {
            std::sync::Arc::make_mut(chunk).classes = vec![MEADOW];
        }
        for road in &mut terrain.roads {
            road.heights.fill(0.0);
            road.crown = 0.0;
        }
        terrain
    }

    /// `flat`, tilted: rising by `rise` (m per m) along +x, paved.
    #[cfg(test)]
    pub fn tilted(rise: f32) -> Self {
        let mut terrain = Self::flat();
        terrain.set_heights(|x, _| rise * x);
        terrain
    }

    /// Every vertex's height set to `height(x, z)`, the cells' splits found anew.
    #[cfg(test)]
    pub(crate) fn set_heights(&mut self, height: impl Fn(f32, f32) -> f32) {
        let (n, lo, cell) = (self.chunk_cells, self.layout.lo, self.cell);
        let corners: Vec<(usize, usize)> =
            self.chunks.iter().map(|c| self.chunk_corner(c)).collect();
        for (chunk, (x0, z0)) in self.chunks_mut().iter_mut().zip(corners) {
            let chunk = std::sync::Arc::make_mut(chunk);
            for (v, h) in chunk.heights.full(n, chunk.step).iter_mut().enumerate() {
                let (ix, iz) = ((x0 + v % (n + 1)) as f32, (z0 + v / (n + 1)) as f32);
                *h = height(ix * cell + lo.x, iz * cell + lo.y);
            }
        }
        self.find_splits();
    }

    /// `flat` under grass, with a waterway `width` wide along x at z = −50 whose surface is
    /// `depth` over the ground across its whole bed (no banks), for wading.
    #[cfg(test)]
    pub fn flat_stream(width: f32, depth: f32) -> Self {
        let mut terrain = Self::empty();
        let points: Vec<Vec2> = (0..=400)
            .map(|i| Vec2::new(i as f32 - 200.0, -50.0))
            .collect();
        terrain.roads.push(Road {
            kind: RoadKind::Water,
            class: RoadClass::Other,
            lanes: 0,
            oneway: 0,
            width,
            bridge: false,
            path: false,
            raised: false,
            kerbed: false,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            aisle: false,
            cycle: Default::default(),
            ends: [(width, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            joins: [None; 2],
            joints: [None; 2],
            meets: Vec::new(),
            crown: 0.0,
            heights: vec![depth; points.len()],
            points,
            lies: Road::lying_plain(&(0..=400).map(|i| i as f32).collect::<Vec<_>>()),
            along: (0..=400).map(|i| i as f32).collect(),
            roughness: 0.0,
            waves: Waves::new(0.0, 1),
            features: Vec::new(),
            in_lots: Vec::new(),
        });
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &[], &terrain.layout));
        terrain
    }
}
