//! Reading a streamed map's layer (`Terrain::from_layer`) and groups (`group`), laid out as
//! `write.rs` writes them. Either may come from anywhere (a server's folder): a damaged one
//! is an error, never a panic, and asks for no more memory than `MOST_LAYER` and
//! `MOST_GROUP` inflated.

use super::write::{GROUP_MAGIC, LAYER_MAGIC, VERSION};
use super::*;
use crate::terrain::file::{
    Bytes, CUT_SHORT, MOST_AREA, MOST_CELLS, MOST_CHUNK, MOST_HEIGHT, boards, lots, patches,
    power_lines, predicted_heights, rail_lines, road_section,
};

/// The most a layer inflates to (bytes; Gerach's about 20 MB).
const MOST_LAYER: usize = 1 << 28;
/// The most a group inflates to (bytes; Gerach's largest under 2 MB).
const MOST_GROUP: usize = 1 << 25;
/// The most chunks a corner's spokes are divided into (as `Terrain::settle_corners`).
const MOST_DIVISIONS: usize = 16;

impl Terrain {
    /// A streamed map from its layer's file (`Terrain::split`'s) with no group here yet
    /// (`add_group`): its roads, corners, lots, rails, power lines and patches, the
    /// layout, the overview; every chunk missing.
    pub fn from_layer(file: &[u8]) -> Result<Self, String> {
        let mut r = Bytes::at_most(file, MOST_LAYER);
        if !r.ahead(16)? || r.take(4)? != LAYER_MAGIC {
            return Err("not a map's layer".into());
        }
        let version = r.u32()?;
        if version != VERSION {
            return Err(format!("unsupported layer version {version}"));
        }
        let fingerprint = u64::from_le_bytes(r.array()?);
        let cell = r.f32()?;
        let chunk_cells = r.u32()? as usize;
        let base = r.f32()?;
        let frame = match r.u8()? {
            0 => None,
            1 => {
                let (lat, lon, zone) = (r.f64()?, r.f64()?, r.u8()?);
                if !(lat.abs() <= 90.0 && lon.abs() <= 180.0 && (1..=60).contains(&zone)) {
                    return Err(format!("{lat}, {lon} (zone {zone}) isn't on Earth"));
                }
                Some(crate::osm::Frame::in_zone(lat, lon, zone))
            }
            byte => return Err(format!("a frame flagged {byte}")),
        };
        let lo = Vec2::new(r.f32()?, r.f32()?);
        let first = IVec2::new(r.u32()? as i32, r.u32()? as i32);
        let (chunks_x, chunks_z) = (r.u32()? as usize, r.u32()? as usize);
        let (cells_x, cells_z) = (
            chunks_x.saturating_mul(chunk_cells),
            chunks_z.saturating_mul(chunk_cells),
        );
        let shape = (1..=MOST_CHUNK).contains(&chunk_cells)
            && chunks_x > 0
            && chunks_z > 0
            && cells_x.saturating_mul(cells_z) <= 4 * MOST_CELLS;
        if !shape || cell <= 0.0 {
            return Err(format!(
                "{chunks_x} × {chunks_z} chunks of {chunk_cells} cells of {cell} m isn't a map"
            ));
        }
        let reach = 2.0 * grid::MOST_REACH;
        let hi = lo + Vec2::new(cells_x as f32, cells_z as f32) * cell;
        if lo.cmplt(Vec2::splat(-reach)).any() || hi.cmpgt(Vec2::splat(reach)).any() {
            return Err(format!("a map at {lo}"));
        }
        let count = chunks_x * chunks_z;
        let mask = r.take(count.div_ceil(8))?;
        let inside: Vec<bool> = (0..count)
            .map(|k| mask[k / 8] >> (k % 8) & 1 != 0)
            .collect();
        let kept = inside.iter().filter(|&&i| i).count();
        let kept_cells = kept.saturating_mul(chunk_cells * chunk_cells);
        if kept == 0 || kept_cells > MOST_CELLS || kept_cells as f32 * cell * cell > MOST_AREA {
            return Err(format!("a map of {kept} chunks"));
        }
        let layout = Layout::new(lo, cell, chunk_cells, chunks_x, chunks_z, &inside);
        // The chunks on the map in order (a slot each), and each one's step.
        let on_map: Vec<usize> = (0..count).filter(|&i| inside[i]).collect();
        let mut steps = vec![0u8; count];
        for &i in &on_map {
            let step = r.u8()?;
            if step == 0 || !chunk_cells.is_multiple_of(usize::from(step)) {
                return Err(format!("a chunk in steps of {step} cells"));
            }
            steps[i] = step;
        }
        let nearest: Vec<u32> = (layout.table.iter())
            .map(|&slot| on_map[slot as usize] as u32)
            .collect();
        for (i, &n) in nearest.iter().enumerate() {
            steps[i] = steps[n as usize];
        }
        let (edge_low, reach) = (r.f32()?, r.f32()?);
        if !(0.0..=1e4).contains(&reach) {
            return Err(format!("things reaching {reach} m"));
        }
        let mut totals = [0u32; LISTS];
        for total in &mut totals {
            *total = r.u32()?;
        }
        let (mut roads, junction_lines, signals, zebras) = road_section(&mut r, &layout)?;
        let mut corners = Vec::with_capacity(r.count(1 + 4 + 2 * 12 + 4 + 1)?);
        for _ in 0..corners.capacity() {
            let byte = r.u8()?;
            let kind =
                RoadKind::from_byte(byte).ok_or_else(|| format!("no road is of kind {byte}"))?;
            let points = r.count(12)?;
            if points < 2 {
                return Err(format!("a corner of {points} points"));
            }
            let points = (0..points)
                .map(|_| {
                    let p = r.point(&layout)?;
                    Ok(Vec3::new(p.x, r.f32()?, p.y))
                })
                .collect::<Result<Vec<Vec3>, String>>()?;
            let divisions = r.u32()? as usize;
            if !(1..=MOST_DIVISIONS).contains(&divisions) {
                return Err(format!("a corner's spokes in {divisions}"));
            }
            let mut corner = Corner::new(kind, points);
            corner.divisions = divisions;
            if r.u8()? != 0 {
                corner.spokes = (1..corner.points.len())
                    .map(|_| (0..=divisions).map(|_| r.f32()).collect())
                    .collect::<Result<_, String>>()?;
            }
            corners.push(corner);
        }
        let lots = lots(&mut r, &layout)?;
        let rail_lines = rail_lines(&mut r, &layout)?;
        let power = power_lines(&mut r, &layout)?;
        let boards = boards(&mut r, &layout)?;
        let patches = patches(&mut r, &layout)?;
        let overview = Overview::read(&mut r, &layout, totals[List::Things as usize], roads.len())?;
        r.finish()?;
        lots::lay_roads(&mut roads, &mut corners, &lots);
        let lot_grid = lots::LotGrid::new(&lots, &layout);
        let patch_grid = lots::LotGrid::of_bounds(patches.iter().map(|p| p.area.bounds()), &layout);
        let size = |chunks: usize| chunks.div_ceil(GROUP);
        let stream = Streamed {
            groups_x: size(chunks_x),
            groups_z: size(chunks_z),
            steps,
            nearest,
            edge_low,
            reach,
            totals,
            groups: BTreeMap::new(),
            ids: Default::default(),
            overview: Some(Arc::new(overview)),
            revision: 0,
            road_bounds: road_bounds(&roads),
            barricades: Default::default(),
            solid: true,
            boxes: BTreeMap::new(),
            layer_tile: None,
            whole: false,
            ways: Default::default(),
        };
        let mut layout = layout;
        layout.table = vec![HERE_NOT; count];
        let mut terrain = Self {
            cells_x,
            cells_z,
            cell,
            chunk_cells,
            road_grid: Arc::new(RoadGrid::of(&[], None, &[], None, &layout, |_| false)),
            layout,
            first,
            chunks: Default::default(),
            base,
            frame,
            roads: roads.into(),
            corners: corners.into(),
            lot_grid,
            lots: lots.into(),
            drive_grid: Default::default(),
            drives: Default::default(),
            patches: patches.into(),
            patch_grid,
            gates: Default::default(),
            things: Default::default(),
            lanterns: Default::default(),
            power: power.into(),
            boards: boards.into(),
            rail_lines: rail_lines.into(),
            plants: Default::default(),
            junction_lines: junction_lines.into(),
            signals: signals.into(),
            zebras: zebras.into(),
            lakes: vec![None; count].into(),
            buildings: Default::default(),
            shapes: Default::default(),
            fences: Default::default(),
            obstacles: Default::default(),
            fingerprint,
            stream: Some(Arc::new(stream)),
        };
        let barricades = Arc::new(terrain.find_barricades());
        Arc::make_mut(terrain.stream.as_mut().expect("streamed")).barricades = barricades;
        terrain.gather_chunks();
        terrain.gather_lists();
        terrain.gather_roads();
        terrain.gather_obstacles();
        Ok(terrain)
    }
}

/// A group's file inflated a piece at a time (`more`), to read once it is
/// (`group_inflated`).
pub(super) struct Inflating {
    state: Box<miniz_oxide::inflate::stream::InflateState>,
    /// How much of the file is inflated, and into what.
    consumed: usize,
    out: Vec<u8>,
}

/// How much `Inflating::more` inflates at a time (bytes out).
const PIECE: usize = 1 << 16;

impl Inflating {
    pub(super) fn new() -> Self {
        Self {
            state: miniz_oxide::inflate::stream::InflateState::new_boxed(
                miniz_oxide::DataFormat::Zlib,
            ),
            consumed: 0,
            out: Vec::new(),
        }
    }

    /// Inflates more of `file` (the same each time), until `slice` seconds have gone:
    /// the bytes once all are, an error if it doesn't inflate (or to more than a group
    /// may), else none yet.
    pub(super) fn more(&mut self, file: &[u8], slice: f32) -> Option<Result<Vec<u8>, String>> {
        use miniz_oxide::{MZFlush, MZStatus, inflate::stream::inflate};
        let start = bevy::platform::time::Instant::now();
        loop {
            let old = self.out.len();
            self.out.resize(old + PIECE, 0);
            let result = inflate(
                &mut self.state,
                &file[self.consumed..],
                &mut self.out[old..],
                MZFlush::None,
            );
            self.consumed += result.bytes_consumed;
            self.out.truncate(old + result.bytes_written);
            match result.status {
                Ok(MZStatus::StreamEnd) => return Some(Ok(std::mem::take(&mut self.out))),
                Ok(_) if result.bytes_written > 0 || result.bytes_consumed > 0 => {}
                _ => return Some(Err("the file is corrupt".into())),
            }
            if self.out.len() > MOST_GROUP {
                return Some(Err("the file is corrupt".into()));
            }
            if start.elapsed().as_secs_f32() >= slice {
                return None;
            }
        }
    }
}

/// A group's file inflated (`Inflating`), as `group` reads it.
pub(super) fn group_inflated(
    terrain: &Terrain,
    stream: &Streamed,
    data: Vec<u8>,
) -> Result<(u32, Group, Vec<u32>), String> {
    read_group(terrain, stream, Bytes::inflated(data))
}

/// A group's file for the streamed map `terrain` (whose state is `stream`): its index,
/// what it brought (no obstacles yet, nor its blocks of the road grid) and the roads and
/// corners reaching into its chunks (ascending, corners numbered after the roads: its
/// blocks are `Terrain::group_blocks` of them).
fn read_group(
    terrain: &Terrain,
    stream: &Streamed,
    mut r: Bytes,
) -> Result<(u32, Group, Vec<u32>), String> {
    let layout = &terrain.layout;
    if !r.ahead(20)? || r.take(4)? != GROUP_MAGIC {
        return Err("not a map's group".into());
    }
    let version = r.u32()?;
    if version != VERSION {
        return Err(format!("unsupported group version {version}"));
    }
    if u64::from_le_bytes(r.array()?) != terrain.fingerprint {
        return Err("a group of another map".into());
    }
    let index = r.u32()?;
    if index as usize >= stream.groups_x * stream.groups_z {
        return Err(format!("no group {index}"));
    }
    let g = UVec2::new(
        index % stream.groups_x as u32,
        index / stream.groups_x as u32,
    );
    let wanted = terrain.group_chunks(g);
    let n = terrain.chunk_cells;
    if r.u32()? as usize != wanted.len() {
        return Err(format!("group {index} without its chunks"));
    }
    let mut chunks = Vec::with_capacity(wanted.len());
    let mut lakes = Vec::new();
    for &want in &wanted {
        let index = r.u32()? as usize;
        let step = usize::from(r.u8()?);
        if index != want || step != stream.step(index) {
            return Err(format!("chunk {index} where {want} was due"));
        }
        let m = n / step;
        let heights = match r.u8()? {
            0 => {
                let cm = predicted_heights(&mut r, m + 1)?;
                let rim = match r.u8()? {
                    0 => None,
                    _ => Some(
                        (0..4 * n)
                            .map(|_| height(&mut r))
                            .collect::<Result<Box<[f32]>, String>>()?,
                    ),
                };
                Heights::Packed { cm, rim }
            }
            1 => {
                if !r.ahead(4 * (n + 1) * (n + 1))? {
                    return Err(CUT_SHORT.into());
                }
                Heights::Full(
                    (0..(n + 1) * (n + 1))
                        .map(|_| height(&mut r))
                        .collect::<Result<_, String>>()?,
                )
            }
            byte => return Err(format!("heights of kind {byte}")),
        };
        let classes = r.take(m * m)?.to_vec();
        let tint = match r.u8()? {
            0 => Vec::new(),
            _ => {
                let bytes = r.take(2 * m * m)?;
                let (light, green) = bytes.split_at(m * m);
                (light.iter().zip(green))
                    .map(|(&l, &g)| [l as i8, g as i8])
                    .collect()
            }
        };
        let ways = match r.u8()? {
            0 => Vec::new(),
            _ => crate::terrain::ways::checked(r.take(m * m)?)?,
        };
        let village = match r.u8()? {
            0 => Vec::new(),
            _ if step == 1 => {
                crate::terrain::village::checked(r.take(crate::terrain::village::layer_bytes(n))?)?
            }
            _ => return Err(format!("a coarse chunk {index} with a village layer")),
        };
        let borders = {
            use crate::terrain::village::Border;
            let bytes = r.count(Border::BYTES)? * Border::BYTES;
            let borders = crate::terrain::format::village::unpacked(r.take(bytes)?);
            Border::checked(&borders, 2 * village.len())?
        };
        let edgings = (0..r.count(1 + 4 + 2 * 8)?)
            .map(|_| r.edging(&terrain.layout))
            .collect::<Result<_, _>>()?;
        let splits = match r.u8()? {
            0 => Vec::new(),
            _ if step == 1 => {
                let words = (n * n).div_ceil(64);
                let bytes = r.take(8 * words)?;
                (bytes.as_chunks::<8>().0.iter())
                    .map(|w| u64::from_le_bytes(*w))
                    .collect()
            }
            _ => return Err(format!("a coarse chunk {index} with splits")),
        };
        chunks.push(Arc::new(Chunk {
            index,
            step,
            classes,
            heights,
            splits,
            tint,
            ways,
            village,
            borders,
            edgings,
        }));
        let side = (n + 1) * (n + 1);
        let levels: Vec<f32> = match r.u8()? {
            0 => continue,
            _ if step != 1 => return Err(format!("a lake in coarse chunk {index}")),
            1 => {
                let (low, high) = r.take(2 * side)?.split_at(side);
                (low.iter().zip(high))
                    .map(|(&l, &h)| match u16::from_le_bytes([l, h]) {
                        u16::MAX => f32::NAN,
                        cm => metres(cm),
                    })
                    .collect()
            }
            2 => {
                let bytes = r.take(4 * side)?;
                let levels: Vec<f32> = (bytes.as_chunks::<4>().0.iter())
                    .map(|w| f32::from_le_bytes(*w))
                    .collect();
                if levels.iter().any(|l| l.is_infinite()) {
                    return Err(format!("a lake's level in chunk {index} isn't one"));
                }
                levels
            }
            byte => return Err(format!("a lake of kind {byte}")),
        };
        let shore = r.take(side)?.to_vec();
        lakes.push((index as u32, Arc::new(water::LakeChunk { levels, shore })));
    }
    // The roads and corners reaching into its blocks.
    let most = (terrain.roads.len() + terrain.corners.len()) as u32;
    let roads = (0..r.count(4)?)
        .map(|_| r.u32())
        .collect::<Result<Vec<u32>, String>>()?;
    if !roads.windows(2).all(|w| w[0] < w[1]) || roads.last().is_some_and(|&last| last >= most) {
        return Err("a group's roads out of order".into());
    }
    let items = read_items(&mut r, layout, &stream.totals)?;
    r.finish()?;
    Ok((
        index,
        Group {
            chunks,
            lakes,
            grid: Default::default(),
            items,
            came: 0,
        },
        roads,
    ))
}

/// An item's place on the whole map: below its list's total, after the one before
/// (`last`).
fn place(
    r: &mut Bytes,
    list: List,
    totals: &[u32; LISTS],
    last: &mut Option<u32>,
) -> Result<u32, String> {
    let k = r.u32()?;
    if k >= totals[list as usize] || last.is_some_and(|l| k <= l) {
        return Err(format!("{list:?} {k} out of order"));
    }
    *last = Some(k);
    Ok(k)
}

/// A height of the ground (m), within reason.
fn height(r: &mut Bytes) -> Result<f32, String> {
    let h = r.f32()?;
    if h.abs() <= 1e5 {
        Ok(h)
    } else {
        Err(format!("ground {h} m up"))
    }
}

/// The things a group carries (as `write_group` writes them), checked: each list's
/// places ascending and on the whole map, and everything they refer to among them.
fn read_items(r: &mut Bytes, layout: &Layout, totals: &[u32; LISTS]) -> Result<Items, String> {
    use crate::buildings::{BuildingKind, RoofShape};
    use crate::fences::{Fence, FenceKind};
    let mut last: Option<u32> = None;
    let points = |r: &mut Bytes, least: usize| -> Result<Vec<Vec2>, String> {
        let count = r.count(8)?;
        if count < least {
            return Err(format!("an outline of {count} points"));
        }
        (0..count).map(|_| r.point(layout)).collect()
    };
    let mut items = Items::default();
    for _ in 0..r.count(4 + 4 + 4 + 1 + 8 + 2 + 3 + 1 + 1 + 4 + 4 + 3)? {
        let k = place(r, List::Buildings, totals, &mut last)?;
        let levels = r.f32()?;
        let outline = points(r, 3)?;
        let flat = r.u8()? != 0;
        let id = u64::from_le_bytes(r.array()?);
        let byte = r.u8()?;
        let kind = BuildingKind::from_byte(byte)
            .ok_or_else(|| format!("no building is of kind {byte}"))?;
        let byte = r.u8()?;
        let roof =
            RoofShape::from_byte(byte).ok_or_else(|| format!("no roof is of shape {byte}"))?;
        let mut colour = || -> Result<Option<[f32; 4]>, String> {
            Ok(match r.u8()? {
                0 => None,
                _ => Some([r.f32()?, r.f32()?, r.f32()?, r.f32()?]),
            })
        };
        let (roof_colour, wall_colour) = (colour()?, colour()?);
        let front = match r.u8()? {
            0 => None,
            _ => Some(Vec2::new(r.f32()?, r.f32()?)),
        };
        let core = r.u8()? != 0;
        let tone = crate::terrain::file::tone(r)?;
        let age = crate::terrain::file::age(r)?;
        let survey = match r.u8()? {
            0 => None,
            _ => Some(crate::terrain::file::survey_roof(r)?),
        };
        let solar = r.f32()?;
        let shape = match r.u32()? {
            u32::MAX => None,
            s if s < totals[List::Shapes as usize] => Some(s),
            s => return Err(format!("no shape {s}")),
        };
        let premises = crate::terrain::file::premises(r)?;
        items.buildings.push((
            k,
            Building {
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
                tone,
                age,
                survey,
                solar,
                shape,
                premises,
            },
        ));
    }
    last = None;
    for _ in 0..r.count(4 + 4 + 4)? {
        let k = place(r, List::Shapes, totals, &mut last)?;
        let building = r.u32()?;
        if building >= totals[List::Buildings as usize] {
            return Err(format!("a shape of building {building}"));
        }
        let parts = (0..r.count(4 + 4 + 4)?)
            .map(|_| {
                let footprint = (0..r.count(4 + 3 * 8)?)
                    .map(|_| points(r, 3))
                    .collect::<Result<Vec<Vec<Vec2>>, String>>()?;
                if footprint.is_empty() {
                    return Err("a shape's part without a footprint".to_string());
                }
                let ground = r.f32()?;
                if ground.abs() > MOST_HEIGHT {
                    return Err(format!("a shape's ground {ground} m up"));
                }
                let (kind, tone, way) = crate::terrain::file::part_looks(r)?;
                let premises = crate::terrain::file::premises(r)?;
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
                                if y.abs() > MOST_HEIGHT {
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
                Ok(ShapePart {
                    footprint,
                    ground,
                    faces,
                    kind,
                    tone,
                    way,
                    premises,
                })
            })
            .collect::<Result<Vec<ShapePart>, String>>()?;
        if parts.is_empty() {
            return Err("a shape without parts".into());
        }
        items.shapes.push((
            k,
            Shape {
                building: building as usize,
                parts,
            },
        ));
    }
    last = None;
    for _ in 0..r.count(4 + 1 + 4 + 4 + 4)? {
        let k = place(r, List::Fences, totals, &mut last)?;
        let byte = r.u8()?;
        let kind = FenceKind::from_byte(byte & 0x7f)
            .ok_or_else(|| format!("no fence is of kind {byte}"))?;
        let (height, width) = (r.f32()?, r.f32()?);
        if !(0.0..=100.0).contains(&height) || !(0.0..=30.0).contains(&width) {
            return Err(format!("a fence {height} m tall, {width} m wide"));
        }
        let points = points(r, 0)?;
        let home = if kind.owned() {
            Some(super::super::file::home(r)?)
        } else {
            None
        };
        items.fences.push((
            k,
            Fence {
                kind,
                generated: byte & 0x80 != 0,
                height,
                width,
                points,
                home,
            },
        ));
    }
    last = None;
    for _ in 0..r.count(4 + 1 + 4 * 4)? {
        let k = place(r, List::Plants, totals, &mut last)?;
        let byte = r.u8()?;
        let kind =
            PlantKind::from_byte(byte).ok_or_else(|| format!("no plant is of kind {byte}"))?;
        let at = r.point(layout)?;
        let (size, crown) = (r.f32()?, r.f32()?);
        if !(0.0..=30.0).contains(&size) || !(0.0..=30.0).contains(&crown) {
            return Err(format!("a plant {size} m tall"));
        }
        items.plants.push((
            k,
            Plant {
                at,
                kind,
                size,
                crown,
            },
        ));
    }
    last = None;
    for _ in 0..r.count(4 + 2 + 4 * 4)? {
        let k = place(r, List::Things, totals, &mut last)?;
        let (kind, variant) = (r.u8()?, r.u8()?);
        if usize::from(kind) >= format::thing::KINDS
            || variant >= format::thing::VARIANTS[usize::from(kind)]
        {
            return Err(format!("no thing is of kind {kind} ({variant})"));
        }
        let at = r.point(layout)?;
        let (angle, height) = (r.f32()?, r.f32()?);
        if angle.abs() > 100.0 || !(height > 0.0 && height <= format::thing::TALLEST as f32) {
            return Err(format!("a thing {height} m tall, turned {angle}"));
        }
        items.things.push((
            k,
            crate::things::Thing {
                kind,
                variant,
                at,
                angle,
                height,
            },
        ));
    }
    last = None;
    for _ in 0..r.count(4 + 3 * 4 + 1)? {
        let k = place(r, List::Lanterns, totals, &mut last)?;
        let at = r.point(layout)?;
        let angle = r.f32()?;
        let wall = r.u8()? != 0;
        items
            .lanterns
            .push((k, crate::lanterns::Lantern { at, angle, wall }));
    }
    last = None;
    for _ in 0..r.count(4 + 1 + 4 + 5 * 4)? {
        let k = place(r, List::Drives, totals, &mut last)?;
        let byte = r.u8()?;
        let kind =
            DriveKind::from_byte(byte).ok_or_else(|| format!("no drive is of kind {byte}"))?;
        let house = r.u32()?;
        if house >= totals[List::Buildings as usize] {
            return Err(format!("a drive of building {house}"));
        }
        let (mouth, end) = (r.point(layout)?, r.point(layout)?);
        let width = r.f32()?;
        if !(0.3..=10.0).contains(&width) || mouth.distance(end) > 100.0 {
            return Err(format!("a drive {width} m wide from {mouth} to {end}"));
        }
        items
            .drives
            .push((k, Drive::new(kind, house as usize, mouth, end, width)));
    }
    last = None;
    for _ in 0..r.count(4 + 8)? {
        let k = place(r, List::Gates, totals, &mut last)?;
        items.gates.push((k, r.point(layout)?));
    }
    // What they refer to is among them.
    let has = |list: &[u32], k: u32| list.binary_search(&k).is_ok();
    let buildings: Vec<u32> = items.buildings.iter().map(|b| b.0).collect();
    let shapes: Vec<u32> = items.shapes.iter().map(|s| s.0).collect();
    let refers = (items.buildings.iter()).all(|(_, b)| b.shape.is_none_or(|s| has(&shapes, s)))
        && (items.shapes.iter()).all(|(_, s)| has(&buildings, s.building as u32))
        && (items.drives.iter()).all(|(_, d)| has(&buildings, d.house as u32));
    if !refers {
        return Err("a group without what its things refer to".into());
    }
    Ok(items)
}
