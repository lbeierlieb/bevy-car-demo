//! The baked map file's reading: the file the server and the editors start with
//! (`Terrain::load`, the repo's), parsing it (`Terrain::parse`: a server's map may be anything, so a
//! damaged file is an error, never a panic), the limits on what a file may hold, its
//! fingerprint and the `Bytes` reader.

use super::*;
use crate::maths;

/// What a baked file may hold, so a damaged one (a server's map may be anything) can't
/// ask for more memory than a map takes: the most it inflates to (bytes; Gerach 155 MB),
/// cells in its chunks (Gerach 28 M; its rectangle up to four times that), cells across a
/// chunk (48), the area of its chunks (m²; Gerach 1.14 × 10⁸),
/// a road's width or taper (m), how far off the map anything lies (m).
const MOST_INFLATED: usize = 1 << 30;
pub(super) const MOST_CELLS: usize = 1 << 26;
pub(super) const MOST_CHUNK: usize = 256;
pub(super) const MOST_AREA: f32 = 4e8;
const MOST_WIDTH: f32 = 1000.0;
const OFF_MAP: f32 = 1000.0;
/// How far a building's face reaches above or below its ground (m).
pub(super) const MOST_HEIGHT: f32 = 500.0;

impl Terrain {
    /// The map in the repo (`file`), as the server and the editors start on it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load() -> Result<Self, String> {
        let path = Self::file().ok_or_else(|| {
            format!("no map: {TERRAIN_FILE} isn't in the working directory or the source tree")
        })?;
        let terrain = Self::read(&path)?;
        info!("Map loaded from {}", path.display());
        Ok(terrain)
    }

    /// Reads a baked map file.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(path: &std::path::Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Where the baked map file is on disk: `assets/gerach.terrain` from the working
    /// directory, or in the source tree the game was built from.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn file() -> Option<std::path::PathBuf> {
        [
            std::path::PathBuf::from(TERRAIN_FILE),
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(TERRAIN_FILE),
        ]
        .into_iter()
        .find(|path| path.is_file())
    }

    /// Gerach built into the tests, read once and copied: most tests need the map, and
    /// reading it takes over a second.
    #[cfg(test)]
    pub fn baked() -> Self {
        static BAKED_MAP: std::sync::LazyLock<Terrain> =
            std::sync::LazyLock::new(|| Terrain::parse(BAKED).expect("Gerach's map is broken"));
        BAKED_MAP.clone()
    }

    /// Gerach's file built into the tests (as a server reads it).
    #[cfg(test)]
    pub fn baked_file() -> &'static [u8] {
        BAKED
    }

    /// Gerach built into the tests read whole (`parse_whole`, read once and copied): to
    /// split, mask (`masked`) or check the map in groups against.
    #[cfg(test)]
    pub fn baked_whole() -> Self {
        static BAKED_WHOLE: std::sync::LazyLock<Terrain> = std::sync::LazyLock::new(|| {
            Terrain::parse_whole(BAKED).expect("Gerach's map is broken")
        });
        BAKED_WHOLE.clone()
    }

    /// Reads a baked map (`parse_whole`) into the one form every map is in: a streamed map
    /// with every group here (`into_groups`: split in memory, its groups put together as
    /// the game's are), its obstacles made.
    pub fn parse(file: &[u8]) -> Result<Self, String> {
        Self::parse_whole(file)?.into_groups()
    }

    /// Parses a baked map (format described in `tools/bake`) whole, inflating it as it
    /// reads (`Bytes`: the whole inflated file is never held), without obstacles: what
    /// `split` splits, and `parse` puts into groups. Chunks are stored at different
    /// resolutions, their heights as the file has them (`Heights`), the vertices of coarse
    /// chunks lying on their coarse triangles, so physics queries match the rendered
    /// surface exactly.
    pub fn parse_whole(file: &[u8]) -> Result<Self, String> {
        let mut r = Bytes::new(file);
        if !r.ahead(8)? || r.take(4)? != b"CSTR" {
            return Err("not a baked terrain file".into());
        }
        let version = r.u32()?;
        if version != format::VERSION {
            return Err(format!(
                "the map file is of version {version}, only {} is read: it must be baked anew",
                format::VERSION
            ));
        }
        let cell = r.f32()?;
        let chunk_cells = r.u32()? as usize;
        let base = r.f32()?;
        let (lat, lon, zone) = (r.f64()?, r.f64()?, r.u8()?);
        if !(lat.abs() <= 90.0 && lon.abs() <= 180.0 && (1..=60).contains(&zone)) {
            return Err(format!("{lat}, {lon} (zone {zone}) isn't on Earth"));
        }
        // The chunk grid's origin (cells from the centre), the rectangle's first chunk on
        // it and its size in chunks.
        let origin = [r.u32()? as i32, r.u32()? as i32].map(i64::from);
        let first = [r.u32()? as i32, r.u32()? as i32].map(i64::from);
        let (chunks_x, chunks_z) = (r.u32()? as usize, r.u32()? as usize);
        let (cells_x, cells_z) = (
            chunks_x.saturating_mul(chunk_cells),
            chunks_z.saturating_mul(chunk_cells),
        );
        // The rectangle may be mostly out (memory follows the chunks on it, below), but
        // within the reach's square.
        let shape = (1..=MOST_CHUNK).contains(&chunk_cells)
            && chunks_x > 0
            && chunks_z > 0
            && cells_x.saturating_mul(cells_z) <= 4 * MOST_CELLS;
        if !shape {
            return Err(format!(
                "{chunks_x} × {chunks_z} chunks of {chunk_cells} cells isn't a map"
            ));
        }
        if cell.is_nan() || cell <= 0.0 {
            return Err(format!("cells of {cell} m"));
        }
        // The rectangle's lower corner (cells from the centre), within reach.
        let corner = [0, 1].map(|k| origin[k] + first[k] * chunk_cells as i64);
        let reach = |c: i64, cells: usize| {
            let (lo, hi) = (
                c as f64 * f64::from(cell),
                (c + cells as i64) as f64 * f64::from(cell),
            );
            lo >= -2.0 * f64::from(grid::MOST_REACH) && hi <= 2.0 * f64::from(grid::MOST_REACH)
        };
        if !(reach(corner[0], cells_x) && reach(corner[1], cells_z)) {
            return Err(format!("a map at {corner:?} cells from its centre"));
        }
        let lo = Vec2::new(corner[0] as f32, corner[1] as f32) * cell;
        let frame = Some(crate::osm::Frame::in_zone(lat, lon, zone));
        let count = chunks_x * chunks_z;
        let mask = r.take(count.div_ceil(8))?;
        let inside: Vec<bool> = (0..count)
            .map(|k| mask[k / 8] >> (k % 8) & 1 != 0)
            .collect();
        let kept = inside.iter().filter(|&&i| i).count();
        if kept == 0 {
            return Err("no chunk is on the map".into());
        }
        let kept_cells = kept.saturating_mul(chunk_cells * chunk_cells);
        let area = kept_cells as f32 * cell * cell;
        if kept_cells > MOST_CELLS || area > MOST_AREA {
            return Err(format!("a map of {kept} chunks, {area} m², is too big"));
        }
        // The least a chunk takes: its step, 2 × 2 heights of 2 bytes, a class.
        if !r.ahead(kept.saturating_mul(10))? {
            return Err(CUT_SHORT.into());
        }
        let mut chunks = Vec::with_capacity(kept);
        for (index, _) in inside.iter().enumerate().filter(|(_, i)| **i) {
            let step = r.u8()? as usize;
            if step == 0 || !chunk_cells.is_multiple_of(step) {
                return Err(format!("a chunk in steps of {step} cells"));
            }
            let m = chunk_cells / step;
            let heights = Heights::Packed {
                cm: predicted_heights(&mut r, m + 1)?,
                rim: None,
            };
            let classes = r.take(m * m)?.to_vec();
            chunks.push(Chunk {
                index,
                step,
                classes,
                heights,
                splits: Vec::new(),
                tint: Vec::new(),
                village: Vec::new(),
                borders: Vec::new(),
                edgings: Vec::new(),
                ways: Vec::new(),
            });
        }
        let layout = Layout::new(lo, cell, chunk_cells, chunks_x, chunks_z, &inside);
        let first = IVec2::new(first[0] as i32, first[1] as i32);
        let (mut roads, junction_lines, signals, zebras) = road_section(&mut r, &layout)?;
        let kind = |byte: u8, kind: Option<RoadKind>| {
            kind.ok_or_else(|| format!("no road is of kind {byte}"))
        };
        // A building: levels, its outline (at least three points), flat, id, kind, roof,
        // two colours, front, core.
        let count = r.count(4 + 4 + 3 * 8 + 1 + 8 + 1 + 1 + 2 * 4 + 2 * 4 + 1)?;
        let mut buildings = Vec::with_capacity(count);
        for _ in 0..buildings.capacity() {
            let levels = r.f32()?;
            let points = r.count(8)?;
            if points < 3 {
                return Err(format!("a building of {points} points"));
            }
            let outline = (0..points)
                .map(|_| r.point(&layout))
                .collect::<Result<_, _>>()?;
            let flat = r.u8()? == 1;
            let id = u64::from_le_bytes(r.array()?);
            let byte = r.u8()?;
            let kind = BuildingKind::from_byte(byte)
                .ok_or_else(|| format!("no building is of kind {byte}"))?;
            let byte = r.u8()?;
            let roof =
                RoofShape::from_byte(byte).ok_or_else(|| format!("no roof is of shape {byte}"))?;
            // A colour: whether tagged, then sRGB.
            let mut colour = || -> Result<Option<[f32; 4]>, String> {
                let [tagged, red, green, blue] = r.array()?;
                let linear = |c: u8| maths::powf(f32::from(c) / 255.0, 2.2);
                Ok((tagged == 1).then(|| [linear(red), linear(green), linear(blue), 1.0]))
            };
            let (roof_colour, wall_colour) = (colour()?, colour()?);
            let front = Vec2::new(r.f32()?, r.f32()?);
            let front = (front.length_squared() > 0.5).then(|| front.normalize());
            let core = r.u8()? == 1;
            buildings.push(Building {
                levels,
                outline,
                flat,
                id,
                kind,
                roof,
                roof_colour,
                wall_colour,
                front,
                core,
                tone: None,
                age: None,
                survey: None,
                solar: 0.0,
                shape: None,
                premises: None,
            });
        }
        let count = r.count(1 + 4 + 4)?;
        let mut fences = Vec::with_capacity(count);
        for _ in 0..fences.capacity() {
            let byte = r.u8()?;
            let kind = FenceKind::from_byte(byte & 0x7f)
                .ok_or_else(|| format!("no fence is of kind {byte}"))?;
            let height = r.f32()?;
            let points = (0..r.count(8)?)
                .map(|_| r.point(&layout))
                .collect::<Result<_, _>>()?;
            fences.push(Fence {
                kind,
                generated: byte & 0x80 != 0,
                height,
                width: 0.0,
                points,
                home: None,
            });
        }
        // A corner: its kind, then its points (the first where its roads meet, at least
        // one on its arc).
        let count = r.count(1 + 4 + 2 * 12)?;
        let mut corners: Vec<Corner> = Vec::with_capacity(count);
        for _ in 0..corners.capacity() {
            let byte = r.u8()?;
            let kind = kind(byte, RoadKind::from_byte(byte))?;
            let count = r.count(12)?;
            if count < 2 {
                return Err(format!("a corner of {count} points"));
            }
            let points = (0..count)
                .map(|_| {
                    let p = r.point(&layout)?;
                    Ok(Vec3::new(p.x, r.f32()?, p.y))
                })
                .collect::<Result<_, String>>()?;
            corners.push(Corner::new(kind, points));
        }
        // A plant: kind, x, z, height.
        let count = r.count(1 + 3 * 4)?;
        let mut plants = Vec::with_capacity(count);
        for _ in 0..plants.capacity() {
            let byte = r.u8()?;
            let kind =
                PlantKind::from_byte(byte).ok_or_else(|| format!("no plant is of kind {byte}"))?;
            let at = r.point(&layout)?;
            let size = r.f32()?;
            if !(0.0..=30.0).contains(&size) {
                return Err(format!("a plant {size} m tall"));
            }
            plants.push(Plant {
                at,
                kind,
                size,
                crown: 0.0,
            });
        }
        // A lake chunk (always at full detail): its index, its vertices' levels (cm above
        // the base; all low bytes, then all high bytes; `u16::MAX`: none), their distances
        // from the shore (half metres).
        let side = (chunk_cells + 1) * (chunk_cells + 1);
        let mut lakes: Vec<Option<std::sync::Arc<water::LakeChunk>>> =
            vec![None; chunks_x * chunks_z];
        for _ in 0..r.count(4 + 3 * side)? {
            let c = r.u32()? as usize;
            let full = (layout.has_index(c)).then(|| &chunks[layout.table[c] as usize]);
            if full.is_none_or(|chunk| chunk.step != 1) {
                return Err(format!("a lake in chunk {c}"));
            }
            let (low, high) = r.take(2 * side)?.split_at(side);
            let levels = (low.iter().zip(high))
                .map(|(&l, &h)| match u16::from_le_bytes([l, h]) {
                    u16::MAX => f32::NAN,
                    cm => metres(cm),
                })
                .collect();
            let shore = r.take(side)?.to_vec();
            lakes[c] = Some(std::sync::Arc::new(water::LakeChunk { levels, shore }));
        }
        let lots = lots(&mut r, &layout)?;
        lots::lay_roads(&mut roads, &mut corners, &lots);
        let lot_grid = lots::LotGrid::new(&lots, &layout);
        let rail_lines = rail_lines(&mut r, &layout)?;
        // A drive or a path to a door: its kind, its house, its mouth and end, its width.
        let count = r.count(1 + 4 + 5 * 4)?;
        let mut drives = Vec::with_capacity(count);
        for _ in 0..count {
            let byte = r.u8()?;
            let kind =
                DriveKind::from_byte(byte).ok_or_else(|| format!("no drive is of kind {byte}"))?;
            let house = r.u32()? as usize;
            if house >= buildings.len() {
                return Err(format!("a drive of building {house}"));
            }
            let (mouth, end) = (r.point(&layout)?, r.point(&layout)?);
            let width = r.f32()?;
            if !(0.3..=10.0).contains(&width) || mouth.distance(end) > 100.0 {
                return Err(format!("a drive {width} m wide from {mouth} to {end}"));
            }
            drives.push(Drive::new(kind, house, mouth, end, width));
        }
        let drive_grid = lots::LotGrid::of_bounds(drives.iter().map(|d| d.area.bounds()), &layout);
        // A gate.
        let gates = (0..r.count(8)?)
            .map(|_| r.point(&layout))
            .collect::<Result<Vec<Vec2>, String>>()?;
        // A placed thing: its kind and look, where, which way, how tall.
        let things = (0..r.count(2 + 4 * 4)?)
            .map(|_| {
                let (kind, variant) = (r.u8()?, r.u8()?);
                if usize::from(kind) >= format::thing::KINDS {
                    return Err(format!("no thing is of kind {kind}"));
                }
                if variant >= format::thing::VARIANTS[usize::from(kind)] {
                    return Err(format!("no thing of kind {kind} looks like {variant}"));
                }
                let at = r.point(&layout)?;
                let angle = r.f32()?;
                if angle.abs() > 100.0 {
                    return Err(format!("a thing turned {angle}"));
                }
                let height = r.f32()?;
                if !(height > 0.0 && height <= format::thing::TALLEST as f32) {
                    return Err(format!("a thing {height} m tall"));
                }
                Ok(crate::things::Thing {
                    kind,
                    variant,
                    at,
                    angle,
                    height,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        // A street lantern: where, which way its arm reaches, whether on a wall.
        let lanterns = (0..r.count(3 * 4 + 1)?)
            .map(|_| {
                let at = r.point(&layout)?;
                let angle = r.f32()?;
                if !angle.is_finite() {
                    return Err(format!("a lantern turned {angle}"));
                }
                let wall = r.u8()? != 0;
                Ok(crate::lanterns::Lantern { at, angle, wall })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let power = power_lines(&mut r, &layout)?;
        let patches = patches(&mut r, &layout)?;
        solar_roofs(&mut r, &mut buildings)?;
        widths(&mut r, &mut plants, &mut fences)?;
        let mut shapes = shapes(&mut r, &layout, &mut buildings)?;
        // The ground's tint.
        for chunk in &mut chunks {
            let m = chunk_cells / chunk.step;
            let bytes = r.take(2 * m * m)?;
            let (light, green) = bytes.split_at(m * m);
            chunk.tint = (light.iter().zip(green))
                .map(|(&l, &g)| [l as i8, g as i8])
                .collect();
        }
        // The villages' ground, where a chunk has any.
        for chunk in &mut chunks {
            if r.u8()? == 0 {
                continue;
            }
            if chunk.step != 1 {
                return Err(format!(
                    "a coarse chunk {} with a village layer",
                    chunk.index
                ));
            }
            chunk.village =
                super::village::checked(r.take(super::village::layer_bytes(chunk_cells))?)?;
        }
        looks(&mut r, &mut buildings, &mut shapes)?;
        // The edgings, each with the chunk it's on, by its place in the file.
        for _ in 0..r.count(4 + 1 + 4 + 2 * 8)? {
            let k = r.u32()? as usize;
            let edging = r.edging(&layout)?;
            (chunks.get_mut(k))
                .ok_or_else(|| format!("an edging on chunk {k}"))?
                .edgings
                .push(edging);
        }
        // The borders' lines of the villages' layers, by the chunk as the edgings.
        for _ in 0..r.count(4 + 4)? {
            let k = r.u32()? as usize;
            let count = r.count(super::village::Border::BYTES)?;
            let bytes = r.take(count * super::village::Border::BYTES)?;
            let borders = super::format::village::unpacked(bytes);
            let chunk = (chunks.get_mut(k))
                .filter(|c| !c.village.is_empty())
                .ok_or_else(|| format!("borders on chunk {k} without a village layer"))?;
            chunk.borders = super::village::Border::checked(&borders, 2 * chunk.village.len())?;
        }
        for building in &mut buildings {
            building.age = age(&mut r)?;
        }
        let boards = boards(&mut r, &layout)?;
        for _ in 0..r.count(4 + 2 + 2 * 2 + 2)? {
            let index = r.u32()? as usize;
            let roof = survey_roof(&mut r)?;
            (buildings.get_mut(index))
                .ok_or_else(|| format!("no building {index} for a roof"))?
                .survey = Some(roof);
        }
        let place = |r: &mut Bytes| r.u32().map(|k| k as usize);
        for _ in 0..r.count(4 + 3)? {
            let index = place(&mut r)?;
            (buildings.get_mut(index))
                .ok_or_else(|| format!("no building {index} for a shop"))?
                .premises = premises(&mut r)?;
        }
        for _ in 0..r.count(4 + 2 + 3)? {
            let (index, part) = (place(&mut r)?, r.u16()? as usize);
            (shapes.get_mut(index))
                .and_then(|s: &mut Shape| s.parts.get_mut(part))
                .ok_or_else(|| format!("no part {part} of a shape {index} for a shop"))?
                .premises = premises(&mut r)?;
        }
        for fence in fences.iter_mut().filter(|f| f.kind.owned()) {
            fence.home = Some(home(&mut r)?);
        }
        // (What follows is never read, but a file damaged there is damaged.)
        r.finish()?;
        let patch_grid = lots::LotGrid::of_bounds(patches.iter().map(|p| p.area.bounds()), &layout);
        let mut terrain = Self {
            cells_x,
            cells_z,
            cell,
            chunk_cells,
            road_grid: std::sync::Arc::new(RoadGrid::new(&roads, &corners, &layout)),
            layout,
            first,
            chunks: std::sync::Arc::new(chunks.into_iter().map(std::sync::Arc::new).collect()),
            base,
            frame,
            roads: roads.into(),
            corners: corners.into(),
            lot_grid,
            lots: lots.into(),
            drive_grid,
            drives: drives.into(),
            patches: patches.into(),
            patch_grid,
            gates: gates.into(),
            things: things.into(),
            lanterns: lanterns.into(),
            power: power.into(),
            boards: boards.into(),
            rail_lines: rail_lines.into(),
            plants: plants.into(),
            junction_lines: junction_lines.into(),
            signals: signals.into(),
            zebras: zebras.into(),
            lakes: lakes.into(),
            buildings: buildings.into(),
            shapes: shapes.into(),
            fences: fences.into(),
            obstacles: Obstacles::default(),
            fingerprint: fingerprint(file),
            stream: None,
        };
        terrain.share_edges();
        terrain.find_splits();
        terrain.settle_corners();
        // The ground under the power lines' supports on the map, as the map's heights
        // have it (beyond the map's chunks the file's).
        let grounds: Vec<Option<f32>> = (terrain.power.supports.iter())
            .map(|s| {
                s.placed
                    .then(|| terrain.sample(s.thing.at.x, s.thing.at.y).0)
            })
            .collect();
        let power = std::sync::Arc::get_mut(&mut terrain.power).expect("its own");
        for (support, ground) in power.supports.iter_mut().zip(grounds) {
            if let Some(ground) = ground {
                support.ground = ground;
            }
        }
        Ok(terrain)
    }
}

/// The roads (a road: kind, flags (a bridge, a path …), class, lanes, oneway, cycle lanes,
/// width, crown, roughness, its ends, lanes each way, the roads its ends run on into,
/// then its points), their features, the junction lines (and signals) and the zebras.
#[allow(clippy::type_complexity)]
pub(super) fn road_section(
    r: &mut Bytes,
    layout: &Layout,
) -> Result<(Vec<Road>, Vec<JunctionLine>, Vec<Signals>, Vec<Zebra>), String> {
    // A width (m) or a taper's length, within reason.
    let width = |r: &mut Bytes| -> Result<f32, String> {
        let width = r.f32()?;
        if (0.0..=MOST_WIDTH).contains(&width) {
            Ok(width)
        } else {
            Err(format!("a road {width} m wide"))
        }
    };
    let kind =
        |byte: u8, kind: Option<RoadKind>| kind.ok_or_else(|| format!("no road is of kind {byte}"));
    // A road: kind, flags (a bridge, a path), class, lanes, oneway, cycle lanes,
    // width, crown, roughness, its ends, lanes each way, the roads its ends run on into, then its
    // points (at least two; each step 6 bytes), how it lies at each (4 bytes) and its ends'
    // nodes (4 bytes each).
    let count = r.count(6 + 3 * 4 + 4 * 4 + 2 + 2 * 5 + 4 + 3 * 4 + 6 + 2 * 4 + 2 * 4)?;
    let mut roads: Vec<Road> = Vec::with_capacity(count);
    for _ in 0..count {
        let byte = r.u8()?;
        let (kind, flags) = (kind(byte, RoadKind::from_byte(byte))?, r.u8()?);
        let (bridge, path) = (flags & 1 != 0, flags & 2 != 0);
        let (raised, kerbed) = (flags & 4 != 0, flags & 8 != 0);
        let (shoulder, in_shoulder) = (flags & 16 != 0, flags & 32 != 0);
        let (roundabout, aisle) = (flags & 64 != 0, flags & 128 != 0);
        let byte = r.u8()?;
        let class =
            RoadClass::from_byte(byte).ok_or_else(|| format!("no road is of class {byte}"))?;
        let lanes = r.u8()?;
        let oneway = match r.u8()? {
            0 => 0,
            1 => 1,
            2 => -1,
            byte => return Err(format!("a road one way by {byte}")),
        };
        let byte = r.u8()?;
        let cycle = [byte & 3, byte >> 2 & 3].map(CycleLane::from_bits);
        let [Some(left), Some(right)] = cycle else {
            return Err(format!("cycle lanes {byte}"));
        };
        let cycle = [left, right];
        let (width_here, crown, roughness) = (width(r)?, r.f32()?, r.f32()?);
        let ends = [(width(r)?, width(r)?), (width(r)?, width(r)?)];
        // Per lane: turns, change.
        let mut ways = [Lanes::default(); 2];
        for way in &mut ways {
            way.count = r.u8()?;
            if usize::from(way.count) > MOST_LANES {
                return Err(format!("a road of {} lanes one way", way.count));
            }
            for lane in &mut way.lanes[..usize::from(way.count)] {
                let (turns, byte) = (r.u8()?, r.u8()?);
                let change = LaneChange::from_byte(byte)
                    .ok_or_else(|| format!("no lane change is {byte}"))?;
                lane.turns = turns & turn::ALL;
                lane.change = change;
            }
        }
        let [forward, backward] = ways;
        let mut runs_into = [None; 2];
        for into in &mut runs_into {
            let (road, end) = (r.u32()?, r.u8()?);
            if road != u32::MAX {
                if road as usize >= count || end > 1 {
                    return Err(format!("a road running into road {road}'s end {end}"));
                }
                *into = Some((road as usize, usize::from(end)));
            }
        }
        // Centimetres along, millimetres up: the first point, then steps.
        let count = r.u32()? as usize;
        if count < 2 {
            return Err(format!("a road of {count} points"));
        }
        let mut at = [r.u32()? as i32, r.u32()? as i32, r.u32()? as i32];
        let (mut points, mut heights) = (Vec::new(), Vec::new());
        if !r.ahead((count - 1).saturating_mul(6))? {
            return Err(CUT_SHORT.into());
        }
        for i in 0..count {
            if i > 0 {
                for v in &mut at {
                    *v = v.wrapping_add(i32::from(r.u16()? as i16));
                }
            }
            points.push(on_map(
                Vec2::new(at[0] as f32, at[1] as f32) / 100.0,
                layout,
            )?);
            heights.push(at[2] as f32 / 1000.0);
        }
        // How it lies at each: cross slope, crown and share (4 bytes); then where the nodes
        // its ends start beside are from them (cm).
        if !r.ahead(count.saturating_mul(4))? {
            return Err(CUT_SHORT.into());
        }
        let mut lies = Vec::with_capacity(count);
        for _ in 0..count {
            lies.push(Lie {
                bank: r.u16()? as i16,
                crown: r.u8()?,
                share: r.u8()?,
            });
        }
        let mut joints = [None; 2];
        for (joint, end) in joints.iter_mut().zip([points[0], points[count - 1]]) {
            let off = [r.u16()? as i16, r.u16()? as i16].map(i32::from);
            if off != [0, 0] {
                let at = (end * 100.0).round().as_ivec2() + IVec2::from(off);
                *joint = Some(on_map(at.as_vec2() / 100.0, layout)?);
            }
        }
        let mut along = vec![0.0];
        for pair in points.windows(2) {
            along.push(along[along.len() - 1] + pair[0].distance(pair[1]));
        }
        // The same bumps whatever else changes in the map.
        let start = (points[0] * 100.0).as_ivec2();
        let seed =
            (start.x as u32).wrapping_mul(73_856_093) ^ (start.y as u32).wrapping_mul(19_349_663);
        roads.push(Road {
            kind,
            class,
            lanes,
            oneway,
            width: width_here,
            bridge,
            path,
            raised,
            kerbed,
            shoulder,
            in_shoulder,
            roundabout,
            aisle,
            cycle,
            ends,
            forward,
            backward,
            runs_into,
            joins: [None; 2],
            joints,
            meets: Vec::new(),
            crown,
            points,
            heights,
            lies,
            along,
            roughness,
            waves: Waves::new(roughness, seed),
            features: Vec::new(),
            in_lots: Vec::new(),
        });
    }
    join_ends(&mut roads);
    find_meetings(&mut roads);
    for _ in 0..r.count(4 + 1 + 4 * 4)? {
        let road = r.u32()? as usize;
        let byte = r.u8()?;
        let kind = Feature::kind_from_byte(byte)
            .ok_or_else(|| format!("no road feature is of kind {byte}"))?;
        let (along, right, size, height) = (r.f32()?, r.f32()?, r.f32()?, r.f32()?);
        let road = (roads.get_mut(road)).ok_or_else(|| format!("no road {road}"))?;
        road.features.push(Feature {
            kind,
            along,
            right,
            size,
            height,
        });
    }
    // A stop or give-way line or traffic signals: road, kind, along.
    let count = r.count(4 + 1 + 4)?;
    let (mut junction_lines, mut signals) = (Vec::with_capacity(count), Vec::new());
    for _ in 0..count {
        let road = r.u32()? as usize;
        let kind = r.u8()?;
        let along = r.f32()?;
        let length = (roads.get(road)).ok_or_else(|| format!("no road {road}"))?;
        if !(0.0..=length.along[length.along.len() - 1] + 1.0).contains(&along) {
            return Err(format!("a junction line {along} m along road {road}"));
        }
        match kind {
            0 | 1 => junction_lines.push(JunctionLine {
                road,
                along,
                stop: kind == 1,
            }),
            2 => signals.push(Signals { road, along }),
            _ => return Err(format!("a junction line of kind {kind}")),
        }
    }
    // A zebra crossing: road, along.
    let count = r.count(4 + 4)?;
    let mut zebras = Vec::with_capacity(count);
    for _ in 0..count {
        let road = r.u32()? as usize;
        let along = r.f32()?;
        let length = (roads.get(road)).ok_or_else(|| format!("no road {road}"))?;
        if !(0.0..=length.along[length.along.len() - 1] + 1.0).contains(&along) {
            return Err(format!("a zebra {along} m along road {road}"));
        }
        zebras.push(Zebra { road, along });
    }
    Ok((roads, junction_lines, signals, zebras))
}

/// The parking lots: per lot its kind and its rings (each closed, so at least four points).
pub(super) fn lots(r: &mut Bytes, layout: &Layout) -> Result<Vec<Lot>, String> {
    let kind =
        |byte: u8, kind: Option<RoadKind>| kind.ok_or_else(|| format!("no road is of kind {byte}"));
    // A parking lot: its kind, its rings (each closed, so at least four points).
    let count = r.count(1 + 4 + 4 + 4 * 8)?;
    let mut lots = Vec::with_capacity(count);
    for _ in 0..count {
        let byte = r.u8()?;
        let kind = kind(byte, RoadKind::from_byte(byte))?;
        let rings = (0..r.count(4 + 4 * 8)?)
            .map(|_| {
                let points = r.count(8)?;
                if points < 4 {
                    return Err(format!("a parking lot's ring of {points} points"));
                }
                (0..points).map(|_| r.point(layout)).collect()
            })
            .collect::<Result<Vec<Vec<Vec2>>, String>>()?;
        if rings.is_empty() {
            return Err("a parking lot without an outline".into());
        }
        lots.push(Lot::new(kind, rings));
    }
    Ok(lots)
}

/// The railway lines: per line its points (x, z, height), then its stops' distances along.
pub(super) fn rail_lines(r: &mut Bytes, layout: &Layout) -> Result<Vec<RailLine>, String> {
    // A railway line: its points (x, z, height), then its stops' distances along.
    let count = r.count(4 + 2 * 12 + 4)?;
    let mut rail_lines = Vec::with_capacity(count);
    for _ in 0..count {
        let points = r.count(12)?;
        if points < 2 {
            return Err(format!("a railway line of {points} points"));
        }
        let (mut at, mut heights) = (Vec::with_capacity(points), Vec::with_capacity(points));
        for _ in 0..points {
            at.push(r.point(layout)?);
            heights.push(r.f32()?);
        }
        let stops = (0..r.count(4)?)
            .map(|_| r.f32())
            .collect::<Result<Vec<f32>, String>>()?;
        let line = RailLine::new(at, heights, stops);
        let length = line.length();
        let in_order = line.stops.windows(2).all(|w| w[0] <= w[1]);
        if !in_order || line.stops.iter().any(|s| !(0.0..=length + 1.0).contains(s)) {
            return Err(format!("a railway line's stops at {:?}", line.stops));
        }
        rail_lines.push(line);
    }
    Ok(rail_lines)
}

/// The power lines: a support is its kind and look, whether it's on the map, where, its
/// ground, which way, how tall; a span its two supports, conductors and voltage.
pub(super) fn power_lines(
    r: &mut Bytes,
    layout: &Layout,
) -> Result<crate::things::power::Lines, String> {
    use crate::things::power::{Lines, Span, Support};
    let supports = (0..r.count(3 + 5 * 4)?)
        .map(|_| {
            let (kind, variant, placed) = (r.u8()?, r.u8()?, r.u8()? != 0);
            let at = r.point(layout)?;
            let (ground, angle, height) = (r.f32()?, r.f32()?, r.f32()?);
            if format::power::head(kind, variant, f64::from(height)).is_none()
                || variant >= format::thing::VARIANTS[usize::from(kind)]
            {
                return Err(format!("no support is of kind {kind} ({variant})"));
            }
            if !(ground.abs() < 1e4 && angle.abs() <= 100.0)
                || !(height > 0.0 && height <= format::thing::TALLEST as f32)
            {
                return Err(format!(
                    "a support {height} m tall at {ground} m, turned {angle}"
                ));
            }
            Ok(Support {
                thing: crate::things::Thing {
                    kind,
                    variant,
                    at,
                    angle,
                    height,
                },
                ground,
                placed,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let spans = (0..r.count(4 + 4 + 2)?)
        .map(|_| {
            let (a, b) = (r.u32()? as usize, r.u32()? as usize);
            let (wires, hv) = (r.u8()?, r.u8()? != 0);
            if a == b || a >= supports.len() || b >= supports.len() || wires > 12 {
                return Err(format!("a span from support {a} to {b} of {wires} wires"));
            }
            Ok(Span { a, b, wires, hv })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Lines { supports, spans })
}

/// What stands on the place-name signs: per sign its place, then its name, municipality,
/// district and next place (each its length in bytes and its UTF-8), and how far that is.
pub(super) fn boards(
    r: &mut Bytes,
    layout: &Layout,
) -> Result<Vec<crate::things::signs::Board>, String> {
    (0..r.count(8 + 4 + 1)?)
        .map(|_| {
            let at = r.point(layout)?;
            let mut text = || -> Result<String, String> {
                let length = usize::from(r.u8()?);
                let bytes = r.take(length)?.to_vec();
                String::from_utf8(bytes).map_err(|_| "a sign's text isn't UTF-8".to_string())
            };
            let (name, municipality, district, next) = (text()?, text()?, text()?, text()?);
            Ok(crate::things::signs::Board {
                at,
                name,
                municipality,
                district,
                next,
                km: r.u8()?,
            })
        })
        .collect()
}

/// The patches (sport pitches, running tracks, cemeteries' paths): what for, the
/// surface, a running track's lanes; the fitted rectangle's middle, angle, length and
/// width; a running track's line; the outline's rings.
pub(super) fn patches(r: &mut Bytes, layout: &Layout) -> Result<Vec<super::Patch>, String> {
    use format::pitch::{sport, surface};
    let count = r.count(3 + 6 * 4 + 4 + 4 + 4 + 4 * 8)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let (what, ground, lanes) = (r.u8()?, r.u8()?, r.u8()?);
        if what >= sport::COUNT || ground >= surface::COUNT || lanes > 12 {
            return Err(format!("no patch is of sport {what} on surface {ground}"));
        }
        let centre = r.point(layout)?;
        let (angle, length, width) = (r.f32()?, r.f32()?, r.f32()?);
        if angle.abs() > 100.0
            || !(0.0..=2000.0).contains(&length)
            || !(0.0..=2000.0).contains(&width)
        {
            return Err(format!("a patch {length} by {width} m, turned {angle}"));
        }
        let line = (0..r.count(8)?)
            .map(|_| r.point(layout))
            .collect::<Result<Vec<Vec2>, String>>()?;
        let rings = (0..r.count(4 + 4 * 8)?)
            .map(|_| {
                let points = r.count(8)?;
                if points < 4 {
                    return Err(format!("a patch's ring of {points} points"));
                }
                (0..points).map(|_| r.point(layout)).collect()
            })
            .collect::<Result<Vec<Vec<Vec2>>, String>>()?;
        if rings.is_empty() {
            return Err("a patch without an outline".into());
        }
        out.push(super::Patch {
            sport: what,
            surface: ground,
            centre,
            angle,
            half: Vec2::new(length, width) / 2.0,
            line,
            lanes,
            area: Lot::new(RoadKind::Asphalt, rings),
        });
    }
    Ok(out)
}

/// The roofs with solar panels: per roof its building (by its place in the list) and the
/// share of its sun side they cover (of 255).
fn solar_roofs(r: &mut Bytes, buildings: &mut [Building]) -> Result<(), String> {
    for _ in 0..r.count(5)? {
        let index = r.u32()? as usize;
        let share = r.u8()?;
        let building = (buildings.get_mut(index))
            .ok_or_else(|| format!("no building {index} for solar panels"))?;
        building.solar = f32::from(share) / 255.0;
    }
    Ok(())
}

/// The buildings' shapes: per shape its building, the buildings it stands for, its parts
/// (footprint rings, the survey's ground, faces: roof or wall, points, triangles).
fn shapes(
    r: &mut Bytes,
    layout: &Layout,
    buildings: &mut [Building],
) -> Result<Vec<Shape>, String> {
    let count = r.count(4 + 4 + 4)?;
    let mut out = Vec::with_capacity(count);
    for s in 0..count {
        let building = r.u32()? as usize;
        let covers = (0..r.count(4)?)
            .map(|_| r.u32().map(|b| b as usize))
            .collect::<Result<Vec<usize>, String>>()?;
        if building >= buildings.len() || !covers.contains(&building) {
            return Err(format!("a shape of building {building}"));
        }
        for &b in &covers {
            let taken = buildings
                .get_mut(b)
                .ok_or_else(|| format!("a shape of building {b}"))?;
            if taken.shape.is_some() {
                return Err(format!("building {b} has two shapes"));
            }
            taken.shape = Some(s as u32);
        }
        let parts = (0..r.count(4 + 4 + 4)?)
            .map(|_| {
                let footprint = (0..r.count(4 + 3 * 8)?)
                    .map(|_| {
                        let points = r.count(8)?;
                        if points < 3 {
                            return Err(format!("a footprint's ring of {points} points"));
                        }
                        (0..points).map(|_| r.point(layout)).collect()
                    })
                    .collect::<Result<Vec<Vec<Vec2>>, String>>()?;
                if footprint.is_empty() {
                    return Err("a shape's part without a footprint".into());
                }
                let ground = r.f32()?;
                let faces = (0..r.count(1 + 4 + 3 * 12 + 4 + 6)?)
                    .map(|_| {
                        let roof = r.u8()? != 0;
                        let n = r.count(12)?;
                        if !(3..=usize::from(u16::MAX)).contains(&n) {
                            return Err(format!("a face of {n} points"));
                        }
                        let points = (0..n)
                            .map(|_| {
                                let p = r.point(layout)?;
                                let y = r.f32()?;
                                if y.is_nan() || y.abs() > MOST_HEIGHT {
                                    return Err(format!("a face's point {y} m up"));
                                }
                                Ok(Vec3::new(p.x, y, p.y))
                            })
                            .collect::<Result<Vec<Vec3>, String>>()?;
                        let triangles = (0..r.count(6)?)
                            .map(|_| {
                                let t = [r.u16()?, r.u16()?, r.u16()?];
                                if t.iter().any(|&k| usize::from(k) >= n) {
                                    return Err(format!("a triangle {t:?} of {n} points"));
                                }
                                Ok(t)
                            })
                            .collect::<Result<Vec<[u16; 3]>, String>>()?;
                        Ok(ShapeFace {
                            roof,
                            points,
                            triangles,
                        })
                    })
                    .collect::<Result<Vec<ShapeFace>, String>>()?;
                if ground.is_nan() || ground.abs() > MOST_HEIGHT {
                    return Err(format!("a shape's ground {ground} m up"));
                }
                Ok(ShapePart {
                    footprint,
                    ground,
                    faces,
                    kind: buildings[building].kind,
                    tone: None,
                    way: None,
                    premises: None,
                })
            })
            .collect::<Result<Vec<ShapePart>, String>>()?;
        if parts.is_empty() {
            return Err("a shape without parts".into());
        }
        out.push(Shape { building, parts });
    }
    Ok(out)
}

/// A roof's tone as a file's byte has it.
pub(super) fn tone(r: &mut Bytes) -> Result<Option<RoofTone>, String> {
    let byte = r.u8()?;
    RoofTone::from_byte(byte).ok_or_else(|| format!("no roof is of tone {byte}"))
}

/// Whose a fence is.
pub(super) fn home(r: &mut Bytes) -> Result<crate::fences::Home, String> {
    use crate::fences::Home;
    Home::from_bytes(r.take(Home::BYTES)?).ok_or_else(|| "a fence of no home".into())
}

/// A home's age as a file's byte has it.
pub(super) fn age(r: &mut Bytes) -> Result<Option<Age>, String> {
    let byte = r.u8()?;
    Age::from_byte(byte).ok_or_else(|| format!("no home is of age {byte}"))
}

/// A fitted box's roof by the survey: its shape (as `roof:shape`'s), the way of its ridge
/// or the way it falls (as a gate's), its eaves' height and its ridge's over them (cm), how
/// far up its gables reach at either end (of 255).
pub(super) fn survey_roof(r: &mut Bytes) -> Result<SurveyRoof, String> {
    use crate::buildings::RoofShape;
    let byte = r.u8()?;
    let shape = match RoofShape::from_byte(byte).flatten() {
        Some(RoofShape::Mansard | RoofShape::Pyramidal) | None => {
            return Err(format!("no roof of the survey is of shape {byte}"));
        }
        Some(shape) => shape,
    };
    let way = way(r)?.unwrap_or(Vec2::X);
    let mut metres = || r.u16().map(|v| f32::from(v) / 100.0);
    let (eave, rise) = (metres()?, metres()?);
    if eave > MOST_HEIGHT || rise > MOST_HEIGHT {
        return Err(format!("a roof {eave} m up and {rise} m high"));
    }
    let mut knee = || r.u8().map(|v| f32::from(v) / 255.0);
    Ok(SurveyRoof {
        shape,
        way,
        eave,
        rise,
        knees: [knee()?, knee()?],
    })
}

/// A way from its byte (`format::looks::way_of_byte`), if it says one.
fn way(r: &mut Bytes) -> Result<Option<Vec2>, String> {
    Ok(super::format::looks::way_of_byte(r.u8()?)
        .map(|a| Vec2::new(maths::cos(a as f32), maths::sin(a as f32))))
}

/// What a shape's part is: its kind, its roof's tone, the way its door or gate faces.
#[allow(clippy::type_complexity)]
pub(super) fn part_looks(
    r: &mut Bytes,
) -> Result<(BuildingKind, Option<RoofTone>, Option<Vec2>), String> {
    let byte = r.u8()?;
    let kind =
        BuildingKind::from_byte(byte).ok_or_else(|| format!("no building is of kind {byte}"))?;
    let tone = tone(r)?;
    Ok((kind, tone, way(r)?))
}

/// What a building that's no home is: its kind (0: none such), the ways its front and its
/// delivery or roller doors face.
pub(super) fn premises(r: &mut Bytes) -> Result<Option<Premises>, String> {
    let byte = r.u8()?;
    let kind = PremisesKind::from_byte(byte).ok_or_else(|| format!("no premises are {byte}"))?;
    let (front, door) = (way(r)?, way(r)?);
    Ok(kind.map(|kind| Premises { kind, front, door }))
}

/// Per building its roof's tone; per shape, per part its looks (`part_looks`).
fn looks(r: &mut Bytes, buildings: &mut [Building], shapes: &mut [Shape]) -> Result<(), String> {
    for building in buildings {
        building.tone = tone(r)?;
    }
    for part in shapes.iter_mut().flat_map(|s| &mut s.parts) {
        (part.kind, part.tone, part.way) = part_looks(r)?;
    }
    Ok(())
}

/// Per plant its crown's radius, per fence its thickness (m, f32; 0: its kind's).
fn widths(r: &mut Bytes, plants: &mut [Plant], fences: &mut [Fence]) -> Result<(), String> {
    for (what, count) in [("plants", plants.len()), ("fences", fences.len())] {
        let listed = r.count(4)?;
        if listed != count {
            return Err(format!("{listed} widths for {count} {what}"));
        }
        for k in 0..count {
            let width = r.f32()?;
            if !(0.0..=30.0).contains(&width) {
                return Err(format!("{what} {width} m wide"));
            }
            if what == "plants" {
                plants[k].crown = width;
            } else {
                fences[k].width = width;
            }
        }
    }
    Ok(())
}

/// A baked file's fingerprint (FNV-1a): players on a server must all drive the same map,
/// and a map sent by the server is checked by it.
pub fn fingerprint(file: &[u8]) -> u64 {
    file.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A chunk's `side`² heights (cm), stored as predicted from their neighbours before them
/// (see `tools/bake`): low bytes, then high bytes.
pub(super) fn predicted_heights(r: &mut Bytes, side: usize) -> Result<Vec<u16>, String> {
    let count = side * side;
    let (low, high) = r.take(2 * count)?.split_at(count);
    let mut cm = vec![0u16; count];
    for j in 0..side {
        for i in 0..side {
            let at = |i: usize, j: usize| cm[j * side + i];
            let guess = match (i, j) {
                (0, 0) => 0,
                (0, _) => at(0, j - 1),
                (_, 0) => at(i - 1, 0),
                _ => at(i - 1, j)
                    .wrapping_add(at(i, j - 1))
                    .wrapping_sub(at(i - 1, j - 1)),
            };
            let k = j * side + i;
            cm[k] = guess.wrapping_add(u16::from_le_bytes([low[k], high[k]]));
        }
    }
    Ok(cm)
}

/// Little-endian reader over the baked file as it inflates: only what's read next is held
/// inflated, a piece of `INFLATE_PIECE` at a time (the whole file inflated would be the
/// parse's biggest part). Reading past its end is an error (a file cut short or not a
/// map), never a panic: a map may come from a server.
pub(super) struct Bytes<'a> {
    /// What's still to inflate.
    input: &'a [u8],
    /// The most it may inflate to (bytes).
    most: usize,
    state: Box<miniz_oxide::inflate::stream::InflateState>,
    /// Inflated, read up to `at`.
    held: Vec<u8>,
    at: usize,
    /// How many bytes were inflated, and whether the file's end was.
    inflated: usize,
    end: bool,
}

/// Why a file that inflated isn't a whole map.
pub(super) const CUT_SHORT: &str = "the file ends too soon";
/// Why a file doesn't inflate.
const CORRUPT: &str = "the file is corrupt";
/// How much `Bytes` inflates at a time (bytes).
const INFLATE_PIECE: usize = 1 << 18;

impl<'a> Bytes<'a> {
    pub(super) fn new(file: &'a [u8]) -> Self {
        Self::at_most(file, MOST_INFLATED)
    }

    /// A reader of a file that may inflate to at most `most` bytes.
    pub(super) fn at_most(file: &'a [u8], most: usize) -> Self {
        Self {
            input: file,
            most,
            state: miniz_oxide::inflate::stream::InflateState::new_boxed(
                miniz_oxide::DataFormat::Zlib,
            ),
            held: Vec::new(),
            at: 0,
            inflated: 0,
            end: false,
        }
    }

    /// A reader of bytes inflated already (`stream::read::Inflating`'s).
    pub(super) fn inflated(data: Vec<u8>) -> Self {
        Self {
            input: &[],
            most: data.len(),
            state: miniz_oxide::inflate::stream::InflateState::new_boxed(
                miniz_oxide::DataFormat::Zlib,
            ),
            inflated: data.len(),
            held: data,
            at: 0,
            end: true,
        }
    }

    /// Whether `n` more bytes follow (inflating as far as that, so a damaged count can't
    /// ask for more than there is); an error if the file doesn't inflate or inflates to
    /// more than `MOST_INFLATED`.
    pub(super) fn ahead(&mut self, n: usize) -> Result<bool, String> {
        use miniz_oxide::{MZFlush, MZStatus, inflate::stream::inflate};
        if self.held.len() - self.at >= n {
            return Ok(true);
        }
        if n > self.most {
            return Ok(false);
        }
        self.held.drain(..self.at);
        self.at = 0;
        while self.held.len() < n && !self.end {
            let old = self.held.len();
            self.held.resize(old + (n - old).max(INFLATE_PIECE), 0);
            let result = inflate(
                &mut self.state,
                self.input,
                &mut self.held[old..],
                MZFlush::None,
            );
            self.input = &self.input[result.bytes_consumed..];
            self.held.truncate(old + result.bytes_written);
            self.inflated += result.bytes_written;
            match result.status {
                Ok(MZStatus::StreamEnd) => self.end = true,
                Ok(_) if result.bytes_written > 0 || result.bytes_consumed > 0 => {}
                _ => return Err(CORRUPT.into()),
            }
            if self.inflated > self.most {
                return Err(CORRUPT.into());
            }
        }
        Ok(self.held.len() >= n)
    }

    pub(super) fn take(&mut self, n: usize) -> Result<&[u8], String> {
        if !self.ahead(n)? {
            return Err(CUT_SHORT.into());
        }
        self.at += n;
        Ok(&self.held[self.at - n..self.at])
    }

    /// Inflates the rest, to the file's end and its checksum: a file damaged past what
    /// was read is still an error.
    pub(super) fn finish(&mut self) -> Result<(), String> {
        while !self.end {
            self.at = self.held.len();
            self.ahead(INFLATE_PIECE)?;
        }
        Ok(())
    }

    pub(super) fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        Ok(self.take(N)?.try_into().expect("N bytes"))
    }

    pub(super) fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    pub(super) fn u16(&mut self) -> Result<u16, String> {
        self.array().map(u16::from_le_bytes)
    }

    pub(super) fn u32(&mut self) -> Result<u32, String> {
        self.array().map(u32::from_le_bytes)
    }

    /// A float, which must be a number.
    pub(super) fn f32(&mut self) -> Result<f32, String> {
        let value = self.array().map(f32::from_le_bytes)?;
        if value.is_finite() {
            Ok(value)
        } else {
            Err("a number in the file isn't one".into())
        }
    }

    pub(super) fn f64(&mut self) -> Result<f64, String> {
        self.array().map(f64::from_le_bytes)
    }

    /// How many of something follow, each at least `least` bytes long: no more than the
    /// rest of the file holds (so a damaged count can't ask for more than there is).
    pub(super) fn count(&mut self, least: usize) -> Result<usize, String> {
        let count = self.u32()? as usize;
        if !self.ahead(count.saturating_mul(least))? {
            return Err(CUT_SHORT.into());
        }
        Ok(count)
    }

    /// An edging (`edging`): its kind and points.
    pub(super) fn edging(&mut self, layout: &Layout) -> Result<super::edging::Edging, String> {
        let kind = self.u8()?;
        let points = (0..self.count(8)?)
            .map(|_| self.point(layout))
            .collect::<Result<_, _>>()?;
        super::edging::Edging::checked(kind, points)
    }

    /// A point in the plane, which must lie on the map's rectangle or near it.
    pub(super) fn point(&mut self, layout: &Layout) -> Result<Vec2, String> {
        on_map(Vec2::new(self.f32()?, self.f32()?), layout)
    }
}

/// `p`, if it lies on the map's rectangle or near it.
pub(super) fn on_map(p: Vec2, layout: &Layout) -> Result<Vec2, String> {
    let near = |p: Vec2| p.cmpge(layout.lo - OFF_MAP).all() && p.cmple(layout.hi() + OFF_MAP).all();
    if near(p) {
        Ok(p)
    } else {
        Err(format!("a point ({}, {}) is far off the map", p.x, p.y))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn the_baked_map_says_where_it_is() {
        let frame = Terrain::baked().frame.unwrap();
        assert_eq!(frame, crate::osm::Frame::around(50.0118569, 10.8455963));
        assert_eq!(frame.zone, 32);
    }

    #[test]
    fn the_baked_map_knows_its_roads_classes_and_junction_lines() {
        let terrain = Terrain::baked();
        let of = |class| terrain.roads.iter().filter(move |r| r.class == class);
        // The motorway's carriageways, one way each, two or three lanes (some of its links
        // are tagged both ways).
        let motorways = of(RoadClass::Motorway).count();
        assert!(motorways >= 30);
        assert!(of(RoadClass::Motorway).filter(|r| r.oneway == 0).count() * 4 < motorways);
        assert!(of(RoadClass::Motorway).any(|r| r.lanes == 3));
        for class in [
            RoadClass::Primary,
            RoadClass::Secondary,
            RoadClass::Tertiary,
        ] {
            assert!(of(class).count() >= 50, "{class:?}");
            assert!(of(class).all(|r| r.for_cars()), "{class:?}");
        }
        assert!(of(RoadClass::Residential).count() >= 300);
        // Paths, sidewalks and waterways are of no class.
        let not_for_cars = terrain.roads.iter().filter(|r| !r.for_cars() || r.raised);
        assert!(
            not_for_cars
                .into_iter()
                .all(|r| r.class == RoadClass::Other)
        );
        // Every stop and give-way line is on a road for cars, within it.
        assert!(terrain.junction_lines.len() >= 200);
        assert!(terrain.junction_lines.iter().any(|l| l.stop));
        for line in &terrain.junction_lines {
            let road = &terrain.roads[line.road];
            assert!(road.for_cars() && !road.raised);
            assert!((0.0..=road.along[road.along.len() - 1] + 0.01).contains(&line.along));
        }
    }

    #[test]
    fn the_baked_map_knows_turn_pockets_and_what_road_ends_run_into() {
        let terrain = Terrain::baked();
        let roads = &terrain.roads;
        for (r, road) in roads.iter().enumerate() {
            for (end, into) in road.runs_into.iter().enumerate() {
                // Ends that run into each other know each other.
                if let Some((other, other_end)) = *into {
                    assert_eq!(roads[other].runs_into[other_end], Some((r, end)));
                }
                // A tapered end runs into the road it widens to (a motorway carriageway
                // may go on into it at a ramp's node).
                // One starting on a two-way road's lane is as wide as that there.
                if let Some(node) = road.joints[end].filter(|_| road.ends[end].1 > 0.0) {
                    let two_way = |other: &&Road| {
                        let last = other.points.len() - 1;
                        other.oneway == 0
                            && other.for_cars()
                            && [0, last].iter().any(|&i| other.points[i] == node)
                    };
                    let other = roads
                        .iter()
                        .find(two_way)
                        .expect("a two-way road ends there");
                    assert!((other.width / 2.0 - road.ends[end].0).abs() < 0.01);
                } else if road.ends[end].1 > 0.0 {
                    let (other, _) = (into.or_else(|| crate::lanes::goes_on(roads, r, end)))
                        .expect("a tapered end runs into a road");
                    assert!((roads[other].width - road.ends[end].0).abs() < 0.01);
                }
            }
            if road.lanes == 0 {
                assert_eq!((road.forward.count, road.backward.count), (0, 0));
            }
        }
        // The B 279's pockets (as way 203963625): two lanes one way, the left one turning
        // left, one lane the other way; the centre line not to be crossed. Per pocket: the
        // way with the turn lane and the end it starts at.
        let pockets: Vec<(usize, &Lanes, &Lanes, usize)> = (roads.iter().enumerate())
            .filter(|(_, road)| road.class == RoadClass::Primary && road.oneway == 0)
            .flat_map(|(r, road)| {
                [
                    (r, &road.forward, &road.backward, 0),
                    (r, &road.backward, &road.forward, 1),
                ]
            })
            .filter(|(r, pocket, back, _)| {
                let lanes = pocket.lanes();
                (roads[*r].lanes, lanes.len(), back.count) == (3, 2, 1)
                    && lanes[0].turns == turn::LEFT
                    && lanes[1].turns & turn::THROUGH != 0
            })
            .collect();
        assert!(pockets.len() >= 20, "{} pockets", pockets.len());
        for (_, pocket, back, _) in &pockets {
            let changes = pocket.lanes().iter().map(|l| l.change);
            if pocket.lanes()[0].change != LaneChange::Untagged {
                let tagged = [LaneChange::NotLeft, LaneChange::Yes];
                assert!(changes.eq(tagged));
                assert_eq!(back.lanes()[0].change, LaneChange::No);
            }
        }
        // At half of them the narrower road before widens into it (the others start at a
        // junction or behind another pocket).
        let widened = (pockets.iter())
            .filter(|(r, _, _, start)| {
                roads[*r].runs_into[*start].is_some_and(|(other, end)| {
                    roads[other].ends[end].1 > 0.0 && roads[other].width < roads[*r].width
                })
            })
            .count();
        assert!(
            widened * 5 > pockets.len() * 2,
            "{widened} of {}",
            pockets.len()
        );
    }

    /// `tiny_file`'s content (inflated) with one of everything a map holds besides: a
    /// bump on the road, a stop line, a zebra, a house, a fence, a corner, a garden's tree,
    /// a parking lot, a railway line, a drive, a gate, a shed, a wayside cross, a lantern,
    /// a power line's span between two poles, a pitch and solar panels on the house.
    pub(in crate::terrain) fn tiny_map_with_everything() -> Vec<u8> {
        let mut out = miniz_oxide::inflate::decompress_to_vec_zlib(&Terrain::tiny_file(0)).unwrap();
        // No features, junction lines, zebras, buildings, fences, corners, plants, lakes,
        // parking lots, railway lines, drives, gates, things, lanterns, power lines,
        // patches, roofs with solar panels, widths, shapes, tint and what follows it.
        out.truncate(out.len() - 84 - 8 - 28);
        let floats = |out: &mut Vec<u8>, floats: &[f32]| {
            for f in floats {
                out.extend_from_slice(&f.to_le_bytes());
            }
        };
        let u32s = |out: &mut Vec<u8>, n: u32| out.extend_from_slice(&n.to_le_bytes());
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.push(1);
        floats(&mut out, &[50.0, 1.0, 4.0, 0.08]);
        // A stop line 60 m along the road.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.push(1);
        floats(&mut out, &[60.0]);
        // A zebra 80 m along it.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        floats(&mut out, &[80.0]);
        u32s(&mut out, 1);
        floats(&mut out, &[2.0]);
        u32s(&mut out, 4);
        floats(&mut out, &[20.0, 20.0, 30.0, 20.0, 30.0, 30.0, 20.0, 30.0]);
        out.push(0);
        // Its id, a house, gabled, a red roof, untagged walls, facing the road, old.
        out.extend_from_slice(&77u64.to_le_bytes());
        out.extend_from_slice(&[0, 2, 1, 170, 50, 40, 0, 0, 0, 0]);
        floats(&mut out, &[-1.0, 0.0]);
        out.push(1);
        u32s(&mut out, 1);
        out.push(0);
        floats(&mut out, &[1.2]);
        u32s(&mut out, 2);
        floats(&mut out, &[-20.0, -50.0, -20.0, 50.0]);
        u32s(&mut out, 1);
        out.push(0);
        u32s(&mut out, 3);
        floats(&mut out, &[3.0, 40.0, 0.0, 8.0, 40.0, 0.0, 3.0, 45.0, 0.0]);
        // A small tree in a garden.
        u32s(&mut out, 1);
        out.push(1);
        floats(&mut out, &[10.0, 10.0, 4.0]);
        // No lakes (they need a chunk at full detail).
        u32s(&mut out, 0);
        // A gravel lot beside the road, one ring.
        u32s(&mut out, 1);
        out.push(1);
        u32s(&mut out, 1);
        u32s(&mut out, 5);
        floats(
            &mut out,
            &[
                -40.0, -20.0, -10.0, -20.0, -10.0, 20.0, -40.0, 20.0, -40.0, -20.0,
            ],
        );
        // A railway line across the road, with a stop on it.
        u32s(&mut out, 1);
        u32s(&mut out, 2);
        floats(&mut out, &[-100.0, 40.0, 0.0, 100.0, 40.0, 0.0]);
        u32s(&mut out, 1);
        floats(&mut out, &[150.0]);
        // A concrete drive beside the house, and a gate.
        u32s(&mut out, 1);
        out.push(1);
        u32s(&mut out, 0);
        floats(&mut out, &[35.0, 4.0, 35.0, 15.0, 2.8]);
        u32s(&mut out, 1);
        floats(&mut out, &[25.0, 18.0]);
        // A shed behind the house, a wayside cross by the road, a goal on the pitch.
        u32s(&mut out, 3);
        out.extend_from_slice(&[format::thing::SHED, 0]);
        floats(&mut out, &[25.0, 36.0, 0.0, 2.3]);
        out.extend_from_slice(&[format::thing::CROSS, 1]);
        floats(&mut out, &[6.0, -30.0, 1.0, 3.2]);
        out.extend_from_slice(&[format::thing::SMALL_GOAL, 1]);
        floats(&mut out, &[-90.0, 0.0, 1.5, 2.0]);
        // A lantern beside the road.
        u32s(&mut out, 1);
        floats(&mut out, &[6.0, 30.0, std::f32::consts::PI]);
        out.push(0);
        // Two poles across the road, the second beyond the map, and the span between.
        u32s(&mut out, 2);
        out.extend_from_slice(&[format::thing::POLE, 1, 1]);
        floats(&mut out, &[-20.0, 60.0, 0.0, 0.0, 11.0]);
        out.extend_from_slice(&[format::thing::POLE, 1, 0]);
        floats(&mut out, &[150.0, 60.0, 1.5, 0.0, 11.0]);
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        u32s(&mut out, 1);
        out.extend_from_slice(&[3, 0]);
        // A small soccer pitch of artificial turf beside the road, 30 by 20 m.
        u32s(&mut out, 1);
        out.extend_from_slice(&[format::pitch::sport::SOCCER, 1, 0]);
        floats(&mut out, &[-75.0, 0.0, 0.0, 30.0, 20.0]);
        u32s(&mut out, 0);
        u32s(&mut out, 1);
        u32s(&mut out, 5);
        floats(
            &mut out,
            &[
                -90.0, -10.0, -60.0, -10.0, -60.0, 10.0, -90.0, 10.0, -90.0, -10.0,
            ],
        );
        // Solar panels on the house's roof, half its sun side.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.push(128);
        // The tree's crown and the fence's thickness.
        u32s(&mut out, 1);
        floats(&mut out, &[2.5]);
        u32s(&mut out, 1);
        floats(&mut out, &[0.0]);
        // The house's survey shape: one part on its outline, a roof slope and a wall.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        u32s(&mut out, 1);
        u32s(&mut out, 1);
        u32s(&mut out, 4);
        floats(&mut out, &[20.0, 20.0, 30.0, 20.0, 30.0, 30.0, 20.0, 30.0]);
        floats(&mut out, &[0.5]);
        u32s(&mut out, 2);
        out.push(1);
        u32s(&mut out, 4);
        floats(
            &mut out,
            &[
                20.0, 20.0, 6.0, 30.0, 20.0, 6.0, 30.0, 25.0, 9.0, 20.0, 25.0, 9.0,
            ],
        );
        u32s(&mut out, 2);
        for k in [0u16, 1, 2, 0, 2, 3] {
            out.extend_from_slice(&k.to_le_bytes());
        }
        out.push(0);
        u32s(&mut out, 3);
        floats(
            &mut out,
            &[20.0, 20.0, 0.5, 30.0, 20.0, 0.5, 25.0, 20.0, 6.0],
        );
        u32s(&mut out, 1);
        for k in [0u16, 1, 2] {
            out.extend_from_slice(&k.to_le_bytes());
        }
        // The tint, a cell per chunk: brightness, then greenness.
        for [l, g] in [[-3i8, 5], [127, -128], [0, 0], [1, -1]] {
            out.extend_from_slice(&[l as u8, g as u8]);
        }
        // No chunk has a layer of the villages' ground; the house's roof is brown, its part
        // a barn's under a grey one, its gate towards z.
        out.extend_from_slice(&[0; 4]);
        out.push(format::looks::BROWN);
        let way = format::looks::byte_of_way(std::f64::consts::FRAC_PI_2);
        out.extend_from_slice(&[2, format::looks::GREY, way]);
        // An edging of setts on the first chunk.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.push(format::edging::SETTS);
        u32s(&mut out, 2);
        floats(&mut out, &[-20.0, -20.0, -10.0, -20.0]);
        // No borders' lines; the house is an old one.
        u32s(&mut out, 0);
        out.push(format::looks::OLD);
        // What stands on a place-name sign (the sign itself isn't there).
        u32s(&mut out, 1);
        floats(&mut out, &[8.0, -40.0]);
        for text in ["Weiler", "Gemeinde Dorf", "Landkreis Tal", "Dorf"] {
            out.push(text.len() as u8);
            out.extend_from_slice(text.as_bytes());
        }
        out.push(3);
        // The house's roof by the survey: gabled at one end, hipped at the other.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.push(3);
        out.push(format::looks::byte_of_way(std::f64::consts::FRAC_PI_2));
        for cm in [520u16, 340] {
            out.extend_from_slice(&cm.to_le_bytes());
        }
        out.extend_from_slice(&[255, 0]);
        // The house is a village shop towards z, its part a car dealer's with a door towards x.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.extend_from_slice(&[format::premises::VILLAGE_SHOP, way, 0]);
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.extend_from_slice(&0u16.to_le_bytes());
        let east = format::looks::byte_of_way(0.0);
        out.extend_from_slice(&[format::premises::CAR_DEALER, way, east]);
        out
    }

    /// The roofs' tones, the homes' ages, the survey's roofs and the parts' kinds and gates
    /// read as written, by a player given the map in pieces too.
    #[test]
    fn a_buildings_looks_are_read() {
        let content = tiny_map_with_everything();
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&content, 1);
        let whole = Terrain::parse_whole(&file).unwrap();
        let split = whole.split().unwrap();
        let mut streamed = Terrain::from_layer(&split.layer).unwrap();
        streamed.add_group(&split.groups[0].1).unwrap();
        for terrain in [&whole, &streamed] {
            assert_eq!(terrain.buildings[0].tone, Some(RoofTone::Brown));
            assert_eq!(terrain.buildings[0].age, Some(Age::Old));
            let roof = terrain.buildings[0].survey.as_ref().unwrap();
            assert_eq!(roof.shape, RoofShape::Hipped);
            assert!(roof.way.distance(Vec2::Y) < 0.02, "{:?}", roof.way);
            assert_eq!((roof.eave, roof.rise, roof.knees), (5.2, 3.4, [1.0, 0.0]));
            let part = &terrain.shapes[0].parts[0];
            assert_eq!(part.kind, BuildingKind::Barn);
            assert_eq!(part.tone, Some(RoofTone::Grey));
            assert!(part.way.unwrap().distance(Vec2::Y) < 0.02, "{:?}", part.way);
            let shop = terrain.buildings[0].premises.unwrap();
            assert_eq!((shop.kind, shop.door), (PremisesKind::VillageShop, None));
            assert!(shop.front.unwrap().distance(Vec2::Y) < 0.02);
            let dealer = part.premises.unwrap();
            assert_eq!(dealer.kind, PremisesKind::CarDealer);
            assert!(dealer.front.unwrap().distance(Vec2::Y) < 0.02);
            assert!(dealer.door.unwrap().distance(Vec2::X) < 0.02);
        }
        assert_eq!(
            whole.shapes[0].parts[0].way,
            streamed.shapes[0].parts[0].way
        );
    }

    /// Whose an old yard's wall is, read as written, by a player given the map in pieces too.
    #[test]
    fn a_yards_walls_know_their_home() {
        use crate::fences::{FenceKind, Home};
        let mut content = tiny_map_with_everything();
        // The map's one fence made a yard's wall.
        let fence: Vec<u8> = ([1u32.to_le_bytes(), [0; 4]].concat()[..5].iter().copied())
            .chain(1.2f32.to_le_bytes())
            .chain(2u32.to_le_bytes())
            .collect();
        let at = (content.windows(fence.len()))
            .position(|w| w == fence)
            .unwrap();
        content[at + 4] = 0x80 | 6;
        content.extend_from_slice(&77u64.to_le_bytes());
        content.extend_from_slice(&78u64.to_le_bytes());
        content.push(0x80 | format::looks::TIMBERED);
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&content, 1);
        let whole = Terrain::parse_whole(&file).unwrap();
        let split = whole.split().unwrap();
        let mut streamed = Terrain::from_layer(&split.layer).unwrap();
        for (_, group) in &split.groups {
            streamed.add_group(group).unwrap();
        }
        for terrain in [&whole, &streamed] {
            let fence = &terrain.fences[0];
            assert_eq!((fence.kind, fence.generated), (FenceKind::YardWall, true));
            let home = Home {
                house: 77,
                barn: 78,
                age: Some(Age::Timbered),
                core: true,
            };
            assert_eq!(fence.home, Some(home));
        }
    }

    /// The edgings read as written, by a player given the map in pieces too, and are laid
    /// on the ground of their chunk.
    #[test]
    fn the_edgings_are_read() {
        let content = tiny_map_with_everything();
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&content, 1);
        let whole = Terrain::parse_whole(&file).unwrap();
        let split = whole.split().unwrap();
        let mut streamed = Terrain::from_layer(&split.layer).unwrap();
        streamed.add_group(&split.groups[0].1).unwrap();
        for terrain in [&whole, &streamed] {
            let edgings = &terrain.chunk(0).unwrap().edgings;
            assert_eq!(edgings.len(), 1);
            assert_eq!(edgings[0].kind, format::edging::SETTS);
            assert_eq!(
                edgings[0].points,
                [Vec2::new(-20.0, -20.0), Vec2::new(-10.0, -20.0)]
            );
            assert!(terrain.chunk(1).unwrap().edgings.is_empty());
        }
        let (mut ground, mut paint) = <(FlatMesh, FlatMesh)>::default();
        whole.ground_mesh(0, false, &mut ground);
        crate::terrain::edging::paint(&whole, 0, &ground, &mut paint);
        let area: f32 = (paint.positions.as_chunks::<3>().0.iter())
            .map(|t| {
                let [a, b, c] = t.map(|p| Vec3::from_array(p).xz());
                (b - a).perp_dot(c - a).abs() / 2.0
            })
            .sum();
        let wide = format::edging::WIDTH[usize::from(format::edging::SETTS)] as f32;
        assert!((area - 10.0 * wide).abs() < 1e-3, "{area}");
    }

    /// A building's survey shape reads as written: the building takes it, its part's
    /// faces and triangles.
    #[test]
    fn a_buildings_shape_is_read() {
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&tiny_map_with_everything(), 1);
        let terrain = Terrain::parse(&file).unwrap();
        assert_eq!(terrain.buildings[0].shape, Some(0));
        let shape = &terrain.shapes[0];
        assert_eq!((shape.building, shape.parts.len()), (0, 1));
        let part = &shape.parts[0];
        assert_eq!((part.ground, part.faces.len()), (0.5, 2));
        assert!(part.faces[0].roof && !part.faces[1].roof);
        assert_eq!(part.faces[0].points[2], Vec3::new(30.0, 9.0, 25.0));
        assert_eq!(part.faces[0].triangles, [[0, 1, 2], [0, 2, 3]]);
    }

    /// The ground's tint reads as written, a brightness and a greenness per cell at the
    /// chunk's resolution.
    #[test]
    fn the_grounds_tint_is_read() {
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&tiny_map_with_everything(), 1);
        let terrain = Terrain::parse(&file).unwrap();
        let tints: Vec<_> = (0..4)
            .map(|c| terrain.chunk(c).unwrap().tint.clone())
            .collect();
        assert_eq!(tints, [[[-3, 5]], [[127, -128]], [[0, 0]], [[1, -1]]]);
    }

    /// A drive reads as written: paved land use on it, its own surface, its house; and the
    /// gate.
    #[test]
    fn a_drive_is_paved_land_of_its_kind() {
        use crate::physics::surface::Surface;
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&tiny_map_with_everything(), 1);
        let terrain = Terrain::parse(&file).unwrap();
        assert_eq!(terrain.drives.len(), 1);
        let drive = terrain
            .drive_at(Vec2::new(35.5, 10.0))
            .expect("on the drive");
        assert_eq!((drive.kind, drive.house), (DriveKind::Concrete, 0));
        assert!(terrain.drive_at(Vec2::new(37.0, 10.0)).is_none());
        assert_eq!(terrain.land_class(35.5, 10.0), PAVED);
        assert_eq!(terrain.surface(35.5, 10.0), Surface::Asphalt);
        assert_eq!(terrain.gates, vec![Vec2::new(25.0, 18.0)]);
        // The house's solar panels.
        assert_eq!(terrain.buildings[0].solar, 128.0 / 255.0);
        // And the shed and the cross, as written.
        assert_eq!(terrain.things.len(), 3);
        assert_eq!(terrain.things[0].kind, format::thing::SHED);
        assert_eq!(
            terrain.things[1],
            crate::things::Thing {
                kind: format::thing::CROSS,
                variant: 1,
                at: Vec2::new(6.0, -30.0),
                angle: 1.0,
                height: 3.2,
            }
        );
        // And the lantern.
        assert_eq!(terrain.lanterns.len(), 1);
        let power = &terrain.power;
        assert_eq!((power.supports.len(), power.spans.len()), (2, 1));
        assert!(power.supports[0].placed && !power.supports[1].placed);
        assert_eq!(power.supports[1].ground, 1.5);
        assert_eq!(
            crate::things::wires::wires(&terrain, &power.spans[0]).len(),
            3
        );
    }

    /// A parking lot reads as written: paved land use inside it, its own surface on the
    /// ground (the file's class beside it).
    #[test]
    fn a_parking_lot_is_paved_land_of_its_kind() {
        use crate::physics::surface::Surface;
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&tiny_map_with_everything(), 1);
        let terrain = Terrain::parse(&file).unwrap();
        assert_eq!(terrain.lots.len(), 1);
        assert!(terrain.lot_at(Vec2::new(-25.0, 0.0)).is_some());
        assert!(terrain.lot_at(Vec2::new(-45.0, 0.0)).is_none());
        assert!(terrain.in_lot(Vec2::new(-25.0, 0.0), 10.0));
        assert!(!terrain.in_lot(Vec2::new(-12.0, 0.0), 10.0));
        assert_eq!(terrain.land_class(-25.0, 0.0), PAVED);
        assert_eq!(terrain.surface(-25.0, 0.0), Surface::Gravel);
        assert_eq!(terrain.surface(-45.0, 0.0), Surface::Asphalt);
        // And the railway line.
        let line = &terrain.rail_lines[0];
        assert_eq!(
            (line.length(), line.stops.as_slice()),
            (200.0, &[150.0][..])
        );
    }

    /// A pitch reads as written: its own surface (artificial turf), the file's class beside
    /// it, its lines painted.
    #[test]
    fn a_pitch_is_ground_of_its_surface() {
        use crate::physics::surface::Surface;
        let file = miniz_oxide::deflate::compress_to_vec_zlib(&tiny_map_with_everything(), 1);
        let terrain = Terrain::parse(&file).unwrap();
        assert_eq!(terrain.patches.len(), 1);
        let pitch = terrain
            .patch_at(Vec2::new(-80.0, 5.0))
            .expect("on the pitch");
        assert_eq!(pitch.half, Vec2::new(15.0, 10.0));
        assert_eq!(terrain.surface(-80.0, 5.0), Surface::Turf);
        assert_eq!(terrain.surface(-95.0, 5.0), Surface::Asphalt);
        assert_eq!(terrain.land_class(-80.0, 5.0), PAVED);
        let index = terrain.chunk_at(pitch.centre);
        let mut paint = FlatMesh::default();
        crate::things::sport::paint(&terrain, index, &mut paint);
        assert!(paint.triangles() > 100, "{} triangles", paint.triangles());
    }

    /// Reads a map's content as the game reads a server's: the file, the houses and trees
    /// to hit, the road network.
    fn read_as_a_server_map(content: &[u8]) -> Result<(), String> {
        let file = miniz_oxide::deflate::compress_to_vec_zlib(content, 1);
        let terrain = Terrain::parse(&file)?;
        crate::traffic::network::Network::new(&terrain);
        crate::markings::Markings::new(&terrain);
        Ok(())
    }

    /// A map file of another version than the bake writes is refused, saying which it is and
    /// which is read.
    #[test]
    fn a_map_file_of_another_version_is_refused() {
        let mut content = tiny_map_with_everything();
        for version in [format::VERSION - 1, format::VERSION + 1] {
            content[4..8].copy_from_slice(&version.to_le_bytes());
            let why = read_as_a_server_map(&content).unwrap_err();
            assert!(
                why.contains(&format!("version {version}, only {} ", format::VERSION)),
                "{why}"
            );
        }
    }

    /// A map file that isn't whole, isn't a map, or is damaged anywhere (a server may send
    /// anything with its fingerprint) is an error saying why, never a panic.
    #[test]
    fn a_damaged_map_file_is_an_error() {
        let file = Terrain::tiny_file(0);
        for length in 0..file.len() {
            assert!(Terrain::parse(&file[..length]).is_err(), "cut at {length}");
        }
        let mut seed = 1u32;
        let garbage: Vec<u8> = (0..file.len())
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect();
        assert!(Terrain::parse(&garbage).is_err());
        // Inflating, but cut short or damaged in every byte in turn.
        let content = tiny_map_with_everything();
        read_as_a_server_map(&content).unwrap();
        let mut panics = Vec::new();
        let mut errors = std::collections::BTreeSet::new();
        let mut tries: Vec<Vec<u8>> = (0..content.len()).map(|n| content[..n].to_vec()).collect();
        for i in 0..content.len() {
            let byte = content[i];
            for value in [
                0,
                1,
                2,
                0x7f,
                0x80,
                0xff,
                byte ^ 1,
                byte ^ 0x10,
                byte ^ 0x40,
            ] {
                let mut damaged = content.clone();
                damaged[i] = value;
                tries.push(damaged);
            }
        }
        for (k, content) in tries.iter().enumerate() {
            match std::panic::catch_unwind(|| read_as_a_server_map(content)) {
                Ok(Ok(())) => {}
                Ok(Err(why)) => {
                    errors.insert(
                        why.split_once(" (")
                            .map_or(why.clone(), |(why, _)| why.into()),
                    );
                }
                Err(_) => panics.push(k),
            }
        }
        assert!(panics.is_empty(), "{} panicked: {panics:?}", panics.len());
        for why in [
            "the file ends too soon",
            "no road is of kind 128",
            "no thing is of kind 128",
            "no thing of kind 13 looks like 128",
            "no patch is of sport 128 on surface 1",
        ] {
            assert!(errors.contains(why), "{errors:?}");
        }
    }

    /// Every vertex of Gerach's chunks reads exactly the height it had when each chunk
    /// kept every vertex's `f32`: the file's centimetres, a coarse chunk's full-detail
    /// vertices on its coarse triangles, then the sides two chunks share made one (the last
    /// of them's, row-major).
    #[test]
    fn every_vertex_reads_the_height_of_a_list_of_them_all() {
        let terrain = Terrain::baked();
        let mut r = Bytes::new(BAKED);
        // The header (as `parse` reads it) up to the rectangle's size and its mask.
        r.take(4 + 4 + 4).unwrap();
        let n = r.u32().unwrap() as usize;
        r.take(4 + 8 + 8 + 1 + 4 * 4).unwrap();
        let (w, h) = (r.u32().unwrap() as usize, r.u32().unwrap() as usize);
        let mask = r.take((w * h).div_ceil(8)).unwrap();
        let inside: Vec<usize> = (0..w * h)
            .filter(|&k| mask[k / 8] >> (k % 8) & 1 != 0)
            .collect();
        let mut lists: Vec<Vec<f32>> = Vec::new();
        for _ in &inside {
            let step = r.u8().unwrap() as usize;
            let m = n / step;
            let cm = predicted_heights(&mut r, m + 1).unwrap();
            let coarse: Vec<f32> = cm.iter().map(|&h| h as f32 / 100.0).collect();
            let mut list = Vec::new();
            for lz in 0..=n {
                for lx in 0..=n {
                    let at = |i: usize, j: usize| coarse[j * (m + 1) + i];
                    list.push(on_coarse_grid(at, m, step, lx, lz));
                }
            }
            lists.push(list);
            r.take(m * m).unwrap();
        }
        let slot = |c: IVec2| -> Option<usize> {
            let inside_rect = c.x >= 0 && c.y >= 0 && (c.x as usize) < w && (c.y as usize) < h;
            let index = c.y as usize * w + c.x as usize;
            inside_rect
                .then(|| inside.binary_search(&index).ok())
                .flatten()
        };
        for k in 0..inside.len() {
            let c = IVec2::new((inside[k] % w) as i32, (inside[k] / w) as i32);
            for d in [
                IVec2::NEG_X,
                IVec2::NEG_Y,
                IVec2::NEG_ONE,
                IVec2::new(1, -1),
            ] {
                let Some(o) = slot(c + d) else { continue };
                let span = |d: i32| match d {
                    -1 => 0..=0,
                    0 => 0..=n,
                    _ => n..=n,
                };
                for lz in span(d.y) {
                    for lx in span(d.x) {
                        let value = lists[k][lz * (n + 1) + lx];
                        let (ox, oz) = (lx as i32 - d.x * n as i32, lz as i32 - d.y * n as i32);
                        lists[o][oz as usize * (n + 1) + ox as usize] = value;
                    }
                }
            }
        }
        assert_eq!(terrain.chunks.len(), lists.len());
        let (mut coarse, mut rims) = (0, 0);
        for (chunk, list) in terrain.chunks.iter().zip(&lists) {
            for (v, want) in list.iter().enumerate() {
                let (lx, lz) = (v % (n + 1), v / (n + 1));
                let here = chunk.height(lx, lz, n);
                assert_eq!(
                    here.to_bits(),
                    want.to_bits(),
                    "chunk {} at ({lx}, {lz})",
                    chunk.index
                );
            }
            coarse += usize::from(chunk.step > 1);
            rims += usize::from(matches!(
                chunk.heights,
                Heights::Packed { rim: Some(_), .. }
            ));
        }
        assert!(
            coarse > 1000 && rims > 100,
            "{coarse} coarse, {rims} with sides of their own"
        );
    }
}
