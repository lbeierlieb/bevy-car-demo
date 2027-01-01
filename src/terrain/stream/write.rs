//! Splitting a whole map into its layer and groups (`Terrain::split`): what each group
//! carries, and the files' layout (read back by `read.rs`, which says it field by field).

use std::collections::BTreeSet;

use super::*;
use crate::fences::Fence;
use crate::things::Thing;

/// A whole map split for streaming: its layer's file and each group's (all compressed).
pub struct Split {
    pub fingerprint: u64,
    pub layer: Vec<u8>,
    pub groups: Vec<(UVec2, Vec<u8>)>,
}

impl Split {
    /// Writes the files into `dir`'s folder of the map (`folder`): the layer and a file per
    /// group, whole or not at all (written beside it, then renamed; a folder there before
    /// is replaced). Returns that folder.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn write(&self, dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
        let out = dir.join(folder(self.fingerprint));
        let part = dir.join(format!("{}.part", folder(self.fingerprint)));
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part)?;
        std::fs::write(part.join(LAYER), &self.layer)?;
        for (g, file) in &self.groups {
            std::fs::write(part.join(group_file(*g)), file)?;
        }
        let _ = std::fs::remove_dir_all(&out);
        std::fs::rename(&part, &out)?;
        Ok(out)
    }

    /// Whether `dir` has the map with `fingerprint` split already, in this layout's
    /// version (its folder's layer says so): `write` would write the same again.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn written(dir: &std::path::Path, fingerprint: u64) -> bool {
        let layer = dir.join(folder(fingerprint)).join(LAYER);
        let head = |file: &[u8]| -> Result<bool, String> {
            let mut r = crate::terrain::file::Bytes::at_most(file, 64);
            Ok(r.ahead(16)?
                && r.take(4)? == LAYER_MAGIC
                && r.u32()? == VERSION
                && u64::from_le_bytes(r.array()?) == fingerprint)
        };
        std::fs::read(layer).is_ok_and(|file| head(&file).unwrap_or(false))
    }
}

/// The files' first bytes and their layout's version.
pub(super) const LAYER_MAGIC: &[u8; 4] = b"CSTL";
pub(super) const GROUP_MAGIC: &[u8; 4] = b"CSTG";
pub(super) const VERSION: u32 = 15;
/// How hard the files are compressed (as the bake's map file).
const LEVEL: u8 = 8;

/// A little-endian writer (the reader is `file::Bytes`).
#[derive(Default)]
pub(super) struct Out(pub(super) Vec<u8>);

impl Out {
    pub(super) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }

    pub(super) fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub(super) fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub(super) fn len(&mut self, n: usize) {
        self.u32(n as u32);
    }

    pub(super) fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub(super) fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub(super) fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub(super) fn point(&mut self, p: Vec2) {
        self.f32(p.x);
        self.f32(p.y);
    }

    pub(super) fn points(&mut self, points: &[Vec2]) {
        self.len(points.len());
        for &p in points {
            self.point(p);
        }
    }

    /// A ring list (a lot's, a footprint's): how many, then each one's points.
    pub(super) fn rings(&mut self, rings: &[Vec<Vec2>]) {
        self.len(rings.len());
        for ring in rings {
            self.points(ring);
        }
    }

    fn compressed(&self) -> Vec<u8> {
        miniz_oxide::deflate::compress_to_vec_zlib(&self.0, LEVEL)
    }
}

/// The byte `from` reads as `value` (its byte in the map file).
fn byte_of<T: PartialEq>(value: &T, from: impl Fn(u8) -> Option<T>) -> Result<u8, String> {
    (0..=u8::MAX)
        .find(|&b| from(b).as_ref() == Some(value))
        .ok_or_else(|| "a value without a byte".to_string())
}

impl Terrain {
    /// Splits a whole map for streaming (`stream`): the whole-map layer and a file per
    /// group of chunks on the map, each compressed. The same map always splits the same
    /// way, and a streamed map made of the files answers as this one on the chunks here.
    pub fn split(&self) -> Result<Split, String> {
        if self.stream.is_some() {
            return Err("only a map read whole (`parse_whole`) splits".into());
        }
        let (carried, reach) = self.carried();
        let groups_x = self.group_count().x as usize;
        // The layer.
        let mut out = Out::default();
        out.0.extend_from_slice(LAYER_MAGIC);
        out.u32(VERSION);
        out.u64(self.fingerprint);
        self.write_layer(&mut out, reach)?;
        let layer = out.compressed();
        // The groups.
        let ways = self.find_ways();
        let mut groups = Vec::new();
        for (g, lists) in carried.iter().enumerate() {
            let at = UVec2::new((g % groups_x) as u32, (g / groups_x) as u32);
            let chunks = self.group_chunks(at);
            if chunks.is_empty() {
                continue;
            }
            let mut out = Out::default();
            out.0.extend_from_slice(GROUP_MAGIC);
            out.u32(VERSION);
            out.u64(self.fingerprint);
            out.u32(g as u32);
            self.write_group(&mut out, &chunks, lists, &ways)?;
            groups.push((at, out.compressed()));
        }
        Ok(Split {
            fingerprint: self.fingerprint,
            layer,
            groups,
        })
    }

    /// What each group (by its index, row by row) carries of each list (places on the
    /// whole map): every thing reaching within `MARGIN` of its chunks or whose making
    /// needs ground there, and what those refer to; and how far any thing's ground
    /// reaches from a point on it (`reach`, `MARGIN` added). The split's (`split`, and in
    /// memory `into_groups`).
    pub(super) fn carried(&self) -> (Vec<[BTreeSet<u32>; LISTS]>, f32) {
        let count = self.chunk_count();
        // The chunk on the map each chunk of the rectangle is drawn from.
        let nearest: Vec<u32> = (0..count)
            .map(|i| self.chunk(i).map_or(i, |c| c.index) as u32)
            .collect();
        let size = self.group_count();
        let groups_x = size.x as usize;
        let group_of = |i: usize| -> u32 {
            let (cx, cz) = (i % self.chunks_x() / GROUP, i / self.chunks_x() / GROUP);
            (cz * groups_x + cx) as u32
        };
        // The groups whose ground something between `lo` and `hi` (and `MARGIN` round)
        // stands on or reaches into.
        let groups_of = |lo: Vec2, hi: Vec2, out: &mut BTreeSet<u32>| {
            let (a, b) = (
                self.layout.chunk_of(lo - MARGIN),
                self.layout.chunk_of(hi + MARGIN),
            );
            let (w, h) = (self.chunks_x() as i32, self.chunks_z() as i32);
            for cz in a.y.clamp(0, h - 1)..=b.y.clamp(0, h - 1) {
                for cx in a.x.clamp(0, w - 1)..=b.x.clamp(0, w - 1) {
                    let i = cz as usize * w as usize + cx as usize;
                    out.insert(group_of(nearest[i] as usize));
                }
            }
        };
        let bounds = |points: &mut dyn Iterator<Item = Vec2>| {
            points.fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)))
        };
        let groups_count = groups_x * size.y as usize;
        // Per group, per list, the things it carries (places on the whole map).
        let mut carried: Vec<[BTreeSet<u32>; LISTS]> = vec![Default::default(); groups_count];
        // The farthest a thing's ground reaches from a point on it.
        let mut reach: f32 = 0.0;
        let mut put = |list: List, k: usize, lo: Vec2, hi: Vec2, measure: bool| {
            if measure {
                reach = reach.max((hi - lo).max_element());
            }
            let mut found = BTreeSet::new();
            groups_of(lo, hi, &mut found);
            for g in found {
                carried[g as usize][list as usize].insert(k as u32);
            }
        };
        let shape_bounds = |shape: &Shape| {
            bounds(&mut shape.parts.iter().flat_map(|part| {
                (part.footprint.iter().flatten().copied()).chain(
                    part.faces
                        .iter()
                        .flat_map(|f| f.points.iter().map(|p| p.xz())),
                )
            }))
        };
        for (k, b) in self.buildings.iter().enumerate() {
            let fitted = crate::buildings::Footprint::fit(&b.outline)
                .map(|f| f.corners().to_vec())
                .unwrap_or_default();
            let (mut lo, mut hi) = bounds(&mut b.outline.iter().copied().chain(fitted));
            if let Some(s) = b.shape.and_then(|s| self.shapes.get(s as usize)) {
                let (a, c) = shape_bounds(s);
                (lo, hi) = (lo.min(a), hi.max(c));
            }
            put(List::Buildings, k, lo, hi, true);
        }
        for (k, s) in self.shapes.iter().enumerate() {
            let (lo, hi) = shape_bounds(s);
            put(List::Shapes, k, lo, hi, true);
        }
        for (k, f) in self.fences.iter().enumerate() {
            // Segment by segment (a long fence passes many groups); each piece's ground is
            // at its ends.
            let wide = f.thickness();
            if f.points.len() < 2 {
                let (lo, hi) = bounds(&mut f.points.iter().copied());
                put(List::Fences, k, lo - wide, hi + wide, false);
            }
            for pair in f.points.windows(2) {
                let (lo, hi) = (pair[0].min(pair[1]), pair[0].max(pair[1]));
                put(List::Fences, k, lo - wide, hi + wide, false);
            }
        }
        for (k, p) in self.plants.iter().enumerate() {
            let r = p.crown.max(p.size);
            put(List::Plants, k, p.at - r, p.at + r, true);
        }
        for (k, t) in self.things.iter().enumerate() {
            let r = (t.size().0.length()).max(format::thing::REACH[usize::from(t.kind)] as f32);
            put(List::Things, k, t.at - r, t.at + r, true);
        }
        for (k, l) in self.lanterns.iter().enumerate() {
            put(List::Lanterns, k, l.at - 2.0, l.at + 2.0, true);
        }
        for (k, d) in self.drives.iter().enumerate() {
            let (lo, hi) = d.area.bounds();
            put(List::Drives, k, lo, hi, true);
        }
        for (k, &g) in self.gates.iter().enumerate() {
            put(List::Gates, k, g, g, false);
        }
        let reach = reach + MARGIN;
        // What their things refer to: a drive's house, a building's shape, a shape's
        // buildings (all it stands for).
        let mut covers: Vec<Vec<u32>> = vec![Vec::new(); self.shapes.len()];
        for (k, b) in self.buildings.iter().enumerate() {
            if let Some(s) = b.shape.filter(|&s| (s as usize) < covers.len()) {
                covers[s as usize].push(k as u32);
            }
        }
        for lists in &mut carried {
            let houses: Vec<u32> = (lists[List::Drives as usize].iter())
                .map(|&d| self.drives[d as usize].house as u32)
                .collect();
            lists[List::Buildings as usize].extend(houses);
            loop {
                let before = (
                    lists[List::Buildings as usize].len(),
                    lists[List::Shapes as usize].len(),
                );
                let shapes: Vec<u32> = (lists[List::Buildings as usize].iter())
                    .filter_map(|&b| self.buildings[b as usize].shape)
                    .collect();
                lists[List::Shapes as usize].extend(shapes);
                let buildings: Vec<u32> = (lists[List::Shapes as usize].iter())
                    .flat_map(|&s| {
                        let shape = &self.shapes[s as usize];
                        std::iter::once(shape.building as u32).chain(covers[s as usize].clone())
                    })
                    .collect();
                lists[List::Buildings as usize].extend(buildings);
                let after = (
                    lists[List::Buildings as usize].len(),
                    lists[List::Shapes as usize].len(),
                );
                if after == before {
                    break;
                }
            }
        }
        (carried, reach)
    }

    /// The layer's content after its head: the map's frame and rectangle, which chunks
    /// are on it and their steps, the lowest ground on its outline, `reach`, how many of
    /// each list it has, then its roads (with their features, junction lines and zebras),
    /// corners (settled), lots, railway lines, power lines, what's on the signs, patches and the overview.
    fn write_layer(&self, out: &mut Out, reach: f32) -> Result<(), String> {
        out.f32(self.cell);
        out.len(self.chunk_cells);
        out.f32(self.base);
        match self.frame {
            Some(frame) => {
                out.u8(1);
                out.f64(frame.center.0);
                out.f64(frame.center.1);
                out.u8(frame.zone);
            }
            None => out.u8(0),
        }
        out.point(self.layout.lo);
        out.u32(self.first.x as u32);
        out.u32(self.first.y as u32);
        out.len(self.chunks_x());
        out.len(self.chunks_z());
        let count = self.chunk_count();
        let mut mask = vec![0u8; count.div_ceil(8)];
        for i in (0..count).filter(|&i| self.has_chunk(i)) {
            mask[i / 8] |= 1 << (i % 8);
        }
        out.0.extend_from_slice(&mask);
        for chunk in self.chunks.iter() {
            out.u8(u8::try_from(chunk.step).map_err(|_| "a chunk's step past 255")?);
        }
        out.f32(self.edge_low());
        out.f32(reach);
        for n in [
            self.buildings.len(),
            self.shapes.len(),
            self.fences.len(),
            self.plants.len(),
            self.things.len(),
            self.lanterns.len(),
            self.drives.len(),
            self.gates.len(),
        ] {
            out.len(n);
        }
        self.write_roads(out)?;
        // Corners: kind, points (x, z, height), then as settled: divisions, each spoke's
        // heights (if any).
        out.len(self.corners.len());
        for corner in self.corners.iter() {
            out.u8(byte_of(&corner.kind, RoadKind::from_byte)?);
            out.len(corner.points.len());
            for p in &corner.points {
                out.point(p.xz());
                out.f32(p.y);
            }
            out.len(corner.divisions);
            out.u8(u8::from(!corner.spokes.is_empty()));
            for spoke in &corner.spokes {
                for &h in spoke {
                    out.f32(h);
                }
            }
        }
        // Lots, rails, power lines and patches as the map file has them.
        out.len(self.lots.len());
        for lot in self.lots.iter() {
            out.u8(byte_of(&lot.kind, RoadKind::from_byte)?);
            out.rings(&lot.rings);
        }
        out.len(self.rail_lines.len());
        for line in self.rail_lines.iter() {
            out.len(line.points.len());
            for (p, h) in line.points.iter().zip(&line.heights) {
                out.point(*p);
                out.f32(*h);
            }
            out.len(line.stops.len());
            for &s in &line.stops {
                out.f32(s);
            }
        }
        let power = &self.power;
        out.len(power.supports.len());
        for s in &power.supports {
            out.u8(s.thing.kind);
            out.u8(s.thing.variant);
            out.u8(u8::from(s.placed));
            out.point(s.thing.at);
            // (A placed one's the map's ground under it: a streamed map's wires are drawn
            // from the layer, `power::ground`.)
            out.f32(crate::things::power::ground(s));
            out.f32(s.thing.angle);
            out.f32(s.thing.height);
        }
        out.len(power.spans.len());
        for s in &power.spans {
            out.len(s.a);
            out.len(s.b);
            out.u8(s.wires);
            out.u8(u8::from(s.hv));
        }
        out.len(self.boards.len());
        for b in self.boards.iter() {
            out.point(b.at);
            for text in [&b.name, &b.municipality, &b.district, &b.next] {
                out.u8(text.len() as u8);
                out.0.extend_from_slice(text.as_bytes());
            }
            out.u8(b.km);
        }
        out.len(self.patches.len());
        for p in self.patches.iter() {
            out.u8(p.sport);
            out.u8(p.surface);
            out.u8(p.lanes);
            out.point(p.centre);
            out.f32(p.angle);
            out.f32(p.half.x * 2.0);
            out.f32(p.half.y * 2.0);
            out.points(&p.line);
            out.rings(&p.area.rings);
        }
        Overview::of(self).write(out, crate::map::image_size(self));
        Ok(())
    }

    /// The roads, their features, junction lines (and signals) and zebras as the map file
    /// has them (`file::road_section` reads them): points in centimetres, heights in
    /// millimetres, exactly as they were read.
    fn write_roads(&self, out: &mut Out) -> Result<(), String> {
        out.len(self.roads.len());
        for road in self.roads.iter() {
            out.u8(byte_of(&road.kind, RoadKind::from_byte)?);
            let flags = [
                road.bridge,
                road.path,
                road.raised,
                road.kerbed,
                road.shoulder,
                road.in_shoulder,
                road.roundabout,
                road.aisle,
            ];
            out.u8((flags.iter().enumerate()).fold(0, |f, (k, &on)| f | (u8::from(on) << k)));
            out.u8(byte_of(&road.class, RoadClass::from_byte)?);
            out.u8(road.lanes);
            out.u8(match road.oneway {
                0 => 0,
                1 => 1,
                _ => 2,
            });
            let [left, right] = road.cycle.map(|c| byte_of(&c, CycleLane::from_bits));
            out.u8(left? | right? << 2);
            out.f32(road.width);
            out.f32(road.crown);
            out.f32(road.roughness);
            for (end, taper) in road.ends {
                out.f32(end);
                out.f32(taper);
            }
            for way in [&road.forward, &road.backward] {
                out.u8(way.count);
                for lane in way.lanes() {
                    out.u8(lane.turns);
                    out.u8(byte_of(&lane.change, LaneChange::from_byte)?);
                }
            }
            for into in road.runs_into {
                match into {
                    Some((r, end)) => {
                        out.len(r);
                        out.u8(end as u8);
                    }
                    None => {
                        out.u32(u32::MAX);
                        out.u8(0);
                    }
                }
            }
            // Centimetres and millimetres, each read back to the bit.
            let cm = |v: f32, per: f32, back: &dyn Fn(i32) -> f32| -> Result<i32, String> {
                let n = (f64::from(v) * f64::from(per)).round() as i32;
                if back(n).to_bits() == v.to_bits() {
                    Ok(n)
                } else {
                    Err(format!("a road's {v} isn't as the map file had it"))
                }
            };
            let along = |n: i32| (Vec2::new(n as f32, 0.0) / 100.0).x;
            let up = |n: i32| n as f32 / 1000.0;
            out.len(road.points.len());
            let mut last = [0i32; 3];
            for (i, (p, h)) in road.points.iter().zip(&road.heights).enumerate() {
                let at = [
                    cm(p.x, 100.0, &along)?,
                    cm(p.y, 100.0, &along)?,
                    cm(*h, 1000.0, &up)?,
                ];
                if i == 0 {
                    for v in at {
                        out.u32(v as u32);
                    }
                } else {
                    for (v, l) in at.iter().zip(last) {
                        let step = i16::try_from(v.wrapping_sub(l))
                            .map_err(|_| "a road's step too long for the map file")?;
                        out.u16(step as u16);
                    }
                }
                last = at;
            }
            for lie in &road.lies {
                out.u16(lie.bank as u16);
                out.u8(lie.crown);
                out.u8(lie.share);
            }
            for (joint, p) in
                (road.joints.iter()).zip([road.points[0], road.points[road.points.len() - 1]])
            {
                let cm = |p: Vec2| (p * 100.0).round().as_ivec2();
                let off = joint.map_or(IVec2::ZERO, |at| cm(at) - cm(p));
                for v in off.to_array() {
                    let v = i16::try_from(v).map_err(|_| "a road's node too far off")?;
                    out.u16(v as u16);
                }
            }
        }
        let features: Vec<(usize, &crate::relief::Feature)> = (self.roads.iter().enumerate())
            .flat_map(|(r, road)| road.features.iter().map(move |f| (r, f)))
            .collect();
        out.len(features.len());
        for (r, f) in features {
            out.len(r);
            out.u8(byte_of(&f.kind, crate::relief::Feature::kind_from_byte)?);
            for v in [f.along, f.right, f.size, f.height] {
                out.f32(v);
            }
        }
        out.len(self.junction_lines.len() + self.signals.len());
        for line in self.junction_lines.iter() {
            out.len(line.road);
            out.u8(u8::from(line.stop));
            out.f32(line.along);
        }
        for signals in self.signals.iter() {
            out.len(signals.road);
            out.u8(2);
            out.f32(signals.along);
        }
        out.len(self.zebras.len());
        for zebra in self.zebras.iter() {
            out.len(zebra.road);
            out.f32(zebra.along);
        }
        Ok(())
    }

    /// A group's content after its head: its chunks, the roads and corners reaching into
    /// their blocks of the road grid, then the things it carries, list by list; `ways`, every
    /// chunk's (`find_ways`).
    fn write_group(
        &self,
        out: &mut Out,
        chunks: &[usize],
        lists: &[BTreeSet<u32>; LISTS],
        ways: &[Vec<u8>],
    ) -> Result<(), String> {
        let n = self.chunk_cells;
        out.len(chunks.len());
        for &index in chunks {
            let chunk = self
                .chunk(index)
                .ok_or("a chunk on the map that isn't here")?;
            out.len(index);
            out.u8(chunk.step as u8);
            match &chunk.heights {
                Heights::Packed { cm, rim } => {
                    out.u8(0);
                    write_predicted(out, cm, n / chunk.step + 1);
                    match rim {
                        Some(rim) => {
                            out.u8(1);
                            for &h in rim.iter() {
                                out.f32(h);
                            }
                        }
                        None => out.u8(0),
                    }
                }
                Heights::Full(heights) => {
                    out.u8(1);
                    for &h in heights {
                        out.f32(h);
                    }
                }
            }
            out.0.extend_from_slice(&chunk.classes);
            out.u8(u8::from(!chunk.tint.is_empty()));
            out.0.extend(chunk.tint.iter().map(|t| t[0] as u8));
            out.0.extend(chunk.tint.iter().map(|t| t[1] as u8));
            let ways = &ways[self.layout.table[index] as usize];
            out.u8(u8::from(!ways.is_empty()));
            out.0.extend_from_slice(ways);
            out.u8(u8::from(!chunk.village.is_empty()));
            out.0.extend_from_slice(&chunk.village);
            out.len(chunk.borders.len());
            let borders: Vec<_> = chunk.borders.iter().map(|b| b.bytes()).collect();
            (out.0).extend(crate::terrain::format::village::packed(&borders));
            out.len(chunk.edgings.len());
            for edging in &chunk.edgings {
                out.u8(edging.kind);
                out.points(&edging.points);
            }
            out.u8(u8::from(!chunk.splits.is_empty()));
            for &word in &chunk.splits {
                out.u64(word);
            }
            match self.lakes[index].as_deref() {
                None => out.u8(0),
                Some(lake) => {
                    // As centimetres (as the map file has them) where every level reads
                    // back to the bit, else as they are.
                    let cm: Option<Vec<u16>> = (lake.levels.iter())
                        .map(|&l| {
                            if l.is_nan() {
                                return Some(u16::MAX);
                            }
                            let c = (f64::from(l) * 100.0).round();
                            ((0.0..65535.0).contains(&c)
                                && metres(c as u16).to_bits() == l.to_bits())
                            .then_some(c as u16)
                        })
                        .collect();
                    match cm {
                        Some(cm) => {
                            out.u8(1);
                            out.0.extend(cm.iter().map(|c| c.to_le_bytes()[0]));
                            out.0.extend(cm.iter().map(|c| c.to_le_bytes()[1]));
                        }
                        None => {
                            out.u8(2);
                            for &l in &lake.levels {
                                out.u32(l.to_bits());
                            }
                        }
                    }
                    out.0.extend_from_slice(&lake.shore);
                }
            }
        }
        // The roads and corners reaching into its blocks.
        let roads = self.roads_in_blocks(chunks);
        out.len(roads.len());
        for r in roads {
            out.u32(r);
        }
        let list = |l: List| &lists[l as usize];
        out.len(list(List::Buildings).len());
        for &k in list(List::Buildings) {
            write_building(out, k, &self.buildings[k as usize])?;
        }
        out.len(list(List::Shapes).len());
        for &k in list(List::Shapes) {
            let shape = &self.shapes[k as usize];
            out.u32(k);
            out.len(shape.building);
            out.len(shape.parts.len());
            for part in &shape.parts {
                out.rings(&part.footprint);
                out.f32(part.ground);
                out.u8(byte_of(
                    &part.kind,
                    crate::buildings::BuildingKind::from_byte,
                )?);
                out.u8(byte_of(&part.tone, crate::buildings::RoofTone::from_byte)?);
                out.u8(way_byte(part.way));
                write_premises(out, part.premises.as_ref())?;
                out.len(part.faces.len());
                for face in &part.faces {
                    out.u8(u8::from(face.roof));
                    out.len(face.points.len());
                    for p in &face.points {
                        out.point(p.xz());
                        out.f32(p.y);
                    }
                    out.len(face.triangles.len());
                    for t in &face.triangles {
                        for &v in t {
                            out.u16(v);
                        }
                    }
                }
            }
        }
        out.len(list(List::Fences).len());
        for &k in list(List::Fences) {
            let fence: &Fence = &self.fences[k as usize];
            out.u32(k);
            out.u8(byte_of(&fence.kind, crate::fences::FenceKind::from_byte)?
                | u8::from(fence.generated) << 7);
            out.f32(fence.height);
            out.f32(fence.width);
            out.points(&fence.points);
            if fence.kind.owned() {
                let home = (fence.home).ok_or("a wall without its home")?;
                out.u64(home.house);
                out.u64(home.barn);
                out.u8(byte_of(&home.age, crate::buildings::Age::from_byte)?
                    | u8::from(home.core) << 7);
            }
        }
        out.len(list(List::Plants).len());
        for &k in list(List::Plants) {
            let plant = &self.plants[k as usize];
            out.u32(k);
            out.u8(byte_of(&plant.kind, PlantKind::from_byte)?);
            out.point(plant.at);
            out.f32(plant.size);
            out.f32(plant.crown);
        }
        out.len(list(List::Things).len());
        for &k in list(List::Things) {
            let thing: &Thing = &self.things[k as usize];
            out.u32(k);
            out.u8(thing.kind);
            out.u8(thing.variant);
            out.point(thing.at);
            out.f32(thing.angle);
            out.f32(thing.height);
        }
        out.len(list(List::Lanterns).len());
        for &k in list(List::Lanterns) {
            let lantern = &self.lanterns[k as usize];
            out.u32(k);
            out.point(lantern.at);
            out.f32(lantern.angle);
            out.u8(u8::from(lantern.wall));
        }
        out.len(list(List::Drives).len());
        for &k in list(List::Drives) {
            let drive = &self.drives[k as usize];
            out.u32(k);
            out.u8(byte_of(&drive.kind, DriveKind::from_byte)?);
            out.len(drive.house);
            out.point(drive.mouth);
            out.point(drive.end);
            out.f32(drive.width);
        }
        out.len(list(List::Gates).len());
        for &k in list(List::Gates) {
            out.u32(k);
            out.point(self.gates[k as usize]);
        }
        Ok(())
    }
}

impl Terrain {
    /// The roads and corners (corners numbered after the roads) reaching into the blocks
    /// of the road grid of `chunks`, ascending: what a group's blocks are made of.
    pub(super) fn roads_in_blocks(&self, chunks: &[usize]) -> Vec<u32> {
        let mut roads: BTreeSet<u32> = BTreeSet::new();
        for &index in chunks {
            roads.extend(self.road_grid.in_block(index));
        }
        roads.into_iter().collect()
    }
}

/// A building as the terrain holds it: its place, levels, outline, flat, OSM id, kind,
/// roof, colours (whether tagged, then linear RGBA), front (whether it has one, then it),
/// core, its roof's tone, its age, its roof by the survey (whether it has one, then it as in
/// the map file), solar share, shape (its place, `u32::MAX`: none), what
/// it is if it's no home (`write_premises`).
fn write_building(out: &mut Out, k: u32, b: &Building) -> Result<(), String> {
    out.u32(k);
    out.f32(b.levels);
    out.points(&b.outline);
    out.u8(u8::from(b.flat));
    out.u64(b.id);
    out.u8(byte_of(&b.kind, crate::buildings::BuildingKind::from_byte)?);
    out.u8(byte_of(&b.roof, crate::buildings::RoofShape::from_byte)?);
    for colour in [b.roof_colour, b.wall_colour] {
        match colour {
            Some(c) => {
                out.u8(1);
                for v in c {
                    out.f32(v);
                }
            }
            None => out.u8(0),
        }
    }
    match b.front {
        Some(f) => {
            out.u8(1);
            out.point(f);
        }
        None => out.u8(0),
    }
    out.u8(u8::from(b.core));
    out.u8(byte_of(&b.tone, crate::buildings::RoofTone::from_byte)?);
    out.u8(byte_of(&b.age, crate::buildings::Age::from_byte)?);
    match &b.survey {
        Some(roof) => {
            out.u8(1);
            out.u8(byte_of(
                &Some(roof.shape),
                crate::buildings::RoofShape::from_byte,
            )?);
            let way = crate::maths::atan2(roof.way.y, roof.way.x);
            out.u8(crate::terrain::format::looks::byte_of_way(f64::from(way)));
            for v in [roof.eave, roof.rise] {
                out.u16((v * 100.0).round() as u16);
            }
            for v in roof.knees {
                out.u8((v * 255.0).round() as u8);
            }
        }
        None => out.u8(0),
    }
    out.f32(b.solar);
    out.u32(b.shape.unwrap_or(u32::MAX));
    write_premises(out, b.premises.as_ref())
}

/// A way (unit; none: 0) as the map file has it: the same to the bit read back.
fn way_byte(way: Option<Vec2>) -> u8 {
    way.map_or(0, |w| {
        crate::terrain::format::looks::byte_of_way(f64::from(crate::maths::atan2(w.y, w.x)))
    })
}

/// What a building or a part that's no home is, as in the map file (`file::premises`).
fn write_premises(out: &mut Out, p: Option<&crate::buildings::Premises>) -> Result<(), String> {
    let kind = crate::buildings::PremisesKind::from_byte;
    out.u8(byte_of(&p.map(|p| p.kind), kind)?);
    out.u8(way_byte(p.and_then(|p| p.front)));
    out.u8(way_byte(p.and_then(|p| p.door)));
    Ok(())
}

/// Heights in centimetres as the map file stores them (`file::predicted_heights` reads
/// them): each as the difference from its prediction by its neighbours before it, low
/// bytes then high bytes.
fn write_predicted(out: &mut Out, cm: &[u16], side: usize) {
    let mut steps = vec![0u16; side * side];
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
            steps[j * side + i] = cm[j * side + i].wrapping_sub(guess);
        }
    }
    out.0.extend(steps.iter().map(|s| s.to_le_bytes()[0]));
    out.0.extend(steps.iter().map(|s| s.to_le_bytes()[1]));
}
