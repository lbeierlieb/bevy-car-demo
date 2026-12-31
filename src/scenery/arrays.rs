//! A chunk's built meshes as plain bytes and back (`write_built`, `read_built`): how the
//! chunks' builder hands a chunk it built to the main thread (`worker`), one buffer (the
//! web's Worker transfers it). Every mesh's attributes and indices as they are, to the
//! bit (the native tests round-trip Gerach's chunks; but the water's, their meshes have
//! no indices, drawn as listed: `FlatMesh::build`), and a group's collision boxes' tile
//! (`write_tile`, `read_tile`) as its parts are. Reading never panics: a damaged buffer
//! is an error.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{
    Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues, VertexFormat,
};
use bevy::prelude::*;

use super::{Built, Layer};
use crate::physics::collision::{TileParts, Upright};
use crate::trees::made::Level;
use crate::trees::placed::{Part, Placed};

/// The attributes a chunk's meshes have, by their number in the bytes.
const ATTRIBUTES: [MeshVertexAttribute; 9] = [
    Mesh::ATTRIBUTE_POSITION,
    Mesh::ATTRIBUTE_NORMAL,
    Mesh::ATTRIBUTE_COLOR,
    Mesh::ATTRIBUTE_UV_0,
    Mesh::ATTRIBUTE_UV_1,
    PACKED_NORMAL,
    PACKED_COLOR,
    crate::buildings::PACKED_UV_0,
    crate::buildings::PACKED_UV_1,
];

/// A chunk mesh's normals and colours as `pack` makes them: bevy's own attributes (the
/// same ids, so the shaders read them where they always do, as floats) in smaller
/// formats, which WebGL 2 has too.
const PACKED_NORMAL: MeshVertexAttribute =
    MeshVertexAttribute::new(Mesh::ATTRIBUTE_NORMAL.name, 1, VertexFormat::Snorm8x4);
const PACKED_COLOR: MeshVertexAttribute =
    MeshVertexAttribute::new(Mesh::ATTRIBUTE_COLOR.name, 5, VertexFormat::Unorm8x4);

/// Packs a chunk mesh's normals into a signed byte each per axis and its colours (linear,
/// 0 to 1) into a byte each per channel: a vertex of 40 bytes is 20 (of 56 with the
/// trees' two UVs, 36), what the GPU keeps and what is uploaded and handed over from the
/// chunks' builder. Not for a mesh whose colours carry other numbers (the water's).
pub(crate) fn pack(mesh: &mut Mesh) {
    if let Some(VertexAttributeValues::Float32x3(normals)) =
        mesh.remove_attribute(Mesh::ATTRIBUTE_NORMAL)
    {
        let snorm = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
        let packed = (normals.iter())
            .map(|n| [snorm(n[0]), snorm(n[1]), snorm(n[2]), 0])
            .collect();
        mesh.insert_attribute(PACKED_NORMAL, VertexAttributeValues::Snorm8x4(packed));
    }
    if let Some(VertexAttributeValues::Float32x4(colors)) =
        mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR)
    {
        let unorm = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let packed = colors.iter().map(|c| c.map(unorm)).collect();
        mesh.insert_attribute(PACKED_COLOR, VertexAttributeValues::Unorm8x4(packed));
    }
}

/// The most vertices or indices a mesh read may have (a chunk's largest has some
/// hundreds of thousands).
const MOST: usize = 1 << 26;

/// Bytes written one after another (little-endian).
#[derive(Default)]
pub(super) struct Writer(pub Vec<u8>);

impl Writer {
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }

    pub fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    pub fn bytes(&mut self, v: &[u8]) {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v);
    }

    fn floats<const N: usize>(&mut self, values: &[[f32; N]]) {
        self.u32(values.len() as u32);
        self.0.reserve(values.len() * N * 4);
        for v in values.iter().flatten() {
            self.0.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// Bytes read one after another, every read checked.
pub(super) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if n > self.0.len() {
            return Err("cut short".into());
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    pub fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    pub fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }

    pub fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8")))
    }

    pub fn f32(&mut self) -> Result<f32, String> {
        let v = f32::from_le_bytes(self.take(4)?.try_into().expect("4"));
        if v.is_finite() {
            Ok(v)
        } else {
            Err(format!("{v} isn't a number"))
        }
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], String> {
        let n = self.u32()? as usize;
        self.take(n)
    }

    /// A count of things at least `each` bytes long (so a damaged one can't ask for more
    /// than there is).
    pub fn count(&mut self, each: usize) -> Result<usize, String> {
        let n = self.u32()? as usize;
        if n > MOST || n.saturating_mul(each) > self.0.len() {
            return Err(format!("{n} of them in {} bytes", self.0.len()));
        }
        Ok(n)
    }

    fn floats<const N: usize>(&mut self) -> Result<Vec<[f32; N]>, String> {
        let n = self.count(4 * N)?;
        let bytes = self.take(n * 4 * N)?;
        // (Not checked finite: what was built is sent as it is, NaN and all.)
        Ok((bytes.as_chunks::<4>().0.as_chunks::<N>().0.iter())
            .map(|v| v.map(f32::from_le_bytes))
            .collect())
    }

    /// Four bytes a vertex (a packed attribute).
    fn bytes4(&mut self) -> Result<Vec<[u8; 4]>, String> {
        let n = self.count(4)?;
        Ok(self.take(4 * n)?.as_chunks::<4>().0.to_vec())
    }

    pub fn done(&self) -> Result<(), String> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(format!("{} bytes too many", self.0.len()))
        }
    }
}

/// Writes a chunk's meshes (its origin and each mesh with its layer); not its crops'
/// outlines, which stay where it was built.
pub(super) fn write_built(out: &mut Writer, built: &Built) {
    for v in built.origin.to_array() {
        out.f32(v);
    }
    out.u8(built.missed as u8);
    out.u32(built.meshes.len() as u32);
    for (layer, mesh) in &built.meshes {
        out.u8(*layer as u8);
        write_mesh(out, mesh);
    }
    out.u8(built.placed.is_some() as u8);
    if let Some(placed) = &built.placed {
        write_placed(out, placed);
    }
    write_words(out, built.growth.as_deref().unwrap_or(&[]));
}

fn write_words(out: &mut Writer, words: &[u32]) {
    out.u32(words.len() as u32);
    out.0.reserve(4 * words.len());
    for word in words {
        out.u32(*word);
    }
}

fn read_words(r: &mut Reader) -> Result<Vec<u32>, String> {
    let n = r.count(4)?;
    Ok((r.take(4 * n)?.as_chunks::<4>().0.iter())
        .map(|b| u32::from_le_bytes(*b))
        .collect())
}

fn write_placed(out: &mut Writer, placed: &Placed) {
    for v in [placed.lo, placed.hi].iter().flat_map(|v| v.to_array()) {
        out.f32(v);
    }
    out.u32(placed.parts.len() as u32);
    for part in &placed.parts {
        out.u8(part.level as u8);
        out.u32(part.start);
        out.u32(part.faces);
    }
    write_words(out, &placed.words);
}

fn read_placed(r: &mut Reader) -> Result<Placed, String> {
    let mut corner = || Ok::<_, String>(Vec3::new(r.f32()?, r.f32()?, r.f32()?));
    let (lo, hi) = (corner()?, corner()?);
    let parts = (0..r.count(9)?)
        .map(|_| {
            let byte = r.u8()?;
            let level = (Level::ALL.get(usize::from(byte)).copied())
                .ok_or_else(|| format!("no trees' level {byte}"))?;
            let (start, faces) = (r.u32()?, r.u32()?);
            Ok(Part {
                level,
                start,
                faces,
            })
        })
        .collect::<Result<_, String>>()?;
    let words = read_words(r)?;
    let placed = Placed {
        words,
        parts,
        lo,
        hi,
    };
    if placed.sound() {
        Ok(placed)
    } else {
        Err("trees past their end".into())
    }
}

/// A chunk's meshes as `write_built` wrote them.
pub(super) fn read_built(r: &mut Reader) -> Result<Built, String> {
    let origin = Vec3::new(r.f32()?, r.f32()?, r.f32()?);
    let missed = r.u8()? != 0;
    let count = r.count(2)?;
    let mut meshes = Vec::with_capacity(count);
    for _ in 0..count {
        let byte = r.u8()?;
        let layer = (Layer::ALL.get(usize::from(byte)).copied())
            .ok_or_else(|| format!("no layer {byte}"))?;
        meshes.push((layer, read_mesh(r)?));
    }
    let placed = match r.u8()? {
        0 => None,
        _ => Some(Box::new(read_placed(r)?)),
    };
    let growth = Some(read_words(r)?).filter(|words| !words.is_empty());
    Ok(Built {
        origin,
        meshes,
        placed,
        growth,
        outlines: Default::default(),
        missed,
    })
}

/// Writes a group's collision boxes' tile (`Tile::parts`) as it is, to the bit.
pub(super) fn write_tile(out: &mut Writer, tile: &TileParts) {
    out.u32(tile.keys.len() as u32);
    out.0
        .reserve(tile.keys.len() * (8 + 28) + (tile.starts.len() + tile.items.len()) * 4);
    for &key in &tile.keys {
        out.u64(key);
    }
    for b in &tile.boxes {
        for v in [
            b.center.x, b.center.y, b.half.x, b.half.y, b.bottom, b.top, b.angle,
        ] {
            out.f32(v);
        }
    }
    for v in [tile.origin.x, tile.origin.y, tile.cell] {
        out.f32(v);
    }
    out.u32(tile.columns);
    out.u32(tile.rows);
    for list in [&tile.starts, &tile.items] {
        out.u32(list.len() as u32);
        for &v in list {
            out.u32(v);
        }
    }
    for v in [tile.lo.x, tile.lo.y, tile.hi.x, tile.hi.y] {
        out.f32(v);
    }
}

/// A tile as `write_tile` wrote it (its parts checked by `Tile::from_parts`).
pub(super) fn read_tile(r: &mut Reader) -> Result<TileParts, String> {
    let n = r.count(8 + 28)?;
    let keys = (0..n).map(|_| r.u64()).collect::<Result<Vec<_>, _>>()?;
    let boxes = (0..n)
        .map(|_| {
            Ok(Upright {
                center: Vec2::new(r.f32()?, r.f32()?),
                half: Vec2::new(r.f32()?, r.f32()?),
                bottom: r.f32()?,
                top: r.f32()?,
                angle: r.f32()?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (origin, cell) = (Vec2::new(r.f32()?, r.f32()?), r.f32()?);
    let (columns, rows) = (r.u32()?, r.u32()?);
    let mut list = || -> Result<Vec<u32>, String> {
        let n = r.count(4)?;
        (0..n).map(|_| r.u32()).collect()
    };
    let (starts, items) = (list()?, list()?);
    Ok(TileParts {
        keys,
        boxes,
        origin,
        cell,
        columns,
        rows,
        starts,
        items,
        lo: Vec2::new(r.f32()?, r.f32()?),
        hi: Vec2::new(r.f32()?, r.f32()?),
    })
}

pub(super) fn write_mesh(out: &mut Writer, mesh: &Mesh) {
    assert_eq!(mesh.primitive_topology(), PrimitiveTopology::TriangleList);
    let attributes: Vec<_> = mesh.attributes().collect();
    out.u8(attributes.len() as u8);
    for (attribute, values) in attributes {
        let k = (ATTRIBUTES.iter())
            .position(|a| a.id == attribute.id && a.format == attribute.format)
            .unwrap_or_else(|| panic!("a chunk's mesh with {}", attribute.name));
        out.u8(k as u8);
        match values {
            VertexAttributeValues::Float32x2(v) => {
                out.u8(2);
                out.floats(v);
            }
            VertexAttributeValues::Float32x3(v) => {
                out.u8(3);
                out.floats(v);
            }
            VertexAttributeValues::Float32x4(v) => {
                out.u8(4);
                out.floats(v);
            }
            VertexAttributeValues::Snorm8x4(v) => {
                out.u8(5);
                out.u32(v.len() as u32);
                out.0.extend(v.iter().flatten().map(|&b| b as u8));
            }
            VertexAttributeValues::Unorm8x4(v) => {
                out.u8(6);
                out.u32(v.len() as u32);
                out.0.extend(v.iter().flatten());
            }
            VertexAttributeValues::Snorm16x2(v) => {
                out.u8(7);
                out.u32(v.len() as u32);
                (out.0).extend(v.iter().flatten().flat_map(|c| c.to_le_bytes()));
            }
            other => panic!(
                "a chunk's mesh's {} as {:?}",
                attribute.name,
                values_format(other)
            ),
        }
    }
    match mesh.indices() {
        None => out.u8(0),
        Some(Indices::U32(indices)) => {
            out.u8(1);
            out.u32(indices.len() as u32);
            for i in indices {
                out.u32(*i);
            }
        }
        Some(Indices::U16(indices)) => {
            out.u8(2);
            out.u32(indices.len() as u32);
            for i in indices {
                out.0.extend_from_slice(&i.to_le_bytes());
            }
        }
    }
}

pub(super) fn read_mesh(r: &mut Reader) -> Result<Mesh, String> {
    // (As every chunk mesh is made: `FlatMesh::build` and the others.)
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    let mut vertices = None;
    for _ in 0..r.u8()? {
        let k = usize::from(r.u8()?);
        let attribute = (ATTRIBUTES.get(k).cloned()).ok_or_else(|| format!("no attribute {k}"))?;
        let values = match r.u8()? {
            2 => VertexAttributeValues::Float32x2(r.floats::<2>()?),
            3 => VertexAttributeValues::Float32x3(r.floats::<3>()?),
            4 => VertexAttributeValues::Float32x4(r.floats::<4>()?),
            5 => VertexAttributeValues::Snorm8x4(
                (r.bytes4()?.into_iter())
                    .map(|v| v.map(|b| b as i8))
                    .collect(),
            ),
            6 => VertexAttributeValues::Unorm8x4(r.bytes4()?),
            7 => VertexAttributeValues::Snorm16x2(
                (r.bytes4()?.into_iter())
                    .map(|[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
                    .collect(),
            ),
            n => return Err(format!("vertices of kind {n}")),
        };
        if *vertices.get_or_insert(values.len()) != values.len() {
            return Err("attributes of different lengths".into());
        }
        if attribute.format != values_format(&values) {
            return Err(format!("{} of another format", attribute.name));
        }
        mesh.insert_attribute(attribute, values);
    }
    let vertices = vertices.unwrap_or(0) as u32;
    let indices = match r.u8()? {
        0 => None,
        1 => {
            let n = r.count(4)?;
            let indices: Vec<u32> = (r.take(4 * n)?.as_chunks::<4>().0.iter())
                .map(|b| u32::from_le_bytes(*b))
                .collect();
            if indices.iter().any(|&i| i >= vertices) {
                return Err("an index past the vertices".into());
            }
            Some(Indices::U32(indices))
        }
        2 => {
            let n = r.count(2)?;
            let indices: Vec<u16> = (r.take(2 * n)?.as_chunks::<2>().0.iter())
                .map(|b| u16::from_le_bytes(*b))
                .collect();
            if indices.iter().any(|&i| u32::from(i) >= vertices) {
                return Err("an index past the vertices".into());
            }
            Some(Indices::U16(indices))
        }
        n => return Err(format!("indices of kind {n}")),
    };
    if let Some(indices) = indices {
        mesh.insert_indices(indices);
    }
    Ok(mesh)
}

fn values_format(values: &VertexAttributeValues) -> bevy::mesh::VertexFormat {
    values.into()
}

#[cfg(test)]
mod tests {
    use super::super::tests::same;
    use super::super::*;
    use super::*;

    /// A chunk's placed trees come back as they were (and it has no mesh of trees beside
    /// them); damaged ones are an error.
    #[test]
    fn placed_trees_written_read_back_the_same() {
        let terrain = Terrain::baked();
        let parts = Parts::new(&terrain);
        let mut checked = 0;
        for index in (0..terrain.chunk_count()).step_by(97) {
            for trees in [Trees::Detailed, Trees::Leafy] {
                let options = Options {
                    detailed: false,
                    crops: false,
                    trees,
                    ground: true,
                    foliage: true,
                };
                let built = build_chunk(&parts, index, options, Default::default());
                assert!(built.meshes.iter().all(|(layer, _)| *layer != Layer::Trees));
                let mut out = Writer::default();
                write_built(&mut out, &built);
                let back = read_built(&mut Reader(&out.0)).unwrap();
                same(&built, &back, index);
                assert_eq!(built.placed, back.placed);
                assert_eq!(built.growth, back.growth);
                let Some(placed) = built.placed else { continue };
                checked += 1;
                let mut out = Writer::default();
                write_placed(&mut out, &placed);
                for cut in [0, 5, 24, 30, out.0.len() / 2, out.0.len() - 1] {
                    assert!(read_placed(&mut Reader(&out.0[..cut])).is_err());
                }
            }
        }
        assert!(checked > 10, "{checked}");
    }

    /// A chunk built and written as the Worker sends it reads back the same, mesh for
    /// mesh, to the bit (all the chunks of every 40th group of Gerach's whole map: every
    /// layer), and how big and how quick that is; a damaged buffer is an error, never a
    /// panic.
    /// Every chunk mesh's colours but the water's are colours (0 to 1, all `pack` keeps)
    /// and its normals are of unit length or none, so packed they're within a byte's step of what
    /// was built.
    #[test]
    fn chunks_colours_and_normals_pack_into_bytes() {
        let (whole, _) = crate::terrain::stream::tests::gerach();
        let parts = Parts::new(whole);
        let options = Options {
            detailed: true,
            crops: true,
            trees: Trees::Simple,
            ground: true,
            foliage: true,
        };
        for g in whole.groups().into_iter().step_by(40) {
            for index in whole.group_chunks(g) {
                let built = build_meshes(&parts, index, options, Default::default());
                for (layer, mesh) in &built.meshes {
                    if *layer == Layer::Water {
                        continue;
                    }
                    let Some(VertexAttributeValues::Float32x4(colors)) =
                        mesh.attribute(Mesh::ATTRIBUTE_COLOR)
                    else {
                        panic!("{layer:?} without colours");
                    };
                    for c in colors {
                        let colour = c.iter().all(|v| (0.0..=1.0).contains(v));
                        assert!(colour, "{layer:?}: {c:?}");
                    }
                    let Some(VertexAttributeValues::Float32x3(normals)) =
                        mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
                    else {
                        panic!("{layer:?} without normals");
                    };
                    for n in normals {
                        let length = Vec3::from_array(*n).length();
                        // (A degenerate triangle's is none.)
                        let unit = (length - 1.0).abs() < 1e-3 || length == 0.0;
                        assert!(unit, "{layer:?}: {n:?}");
                    }
                    let mut packed = mesh.clone();
                    pack(&mut packed);
                    assert!(packed.attribute(PACKED_NORMAL).is_some(), "{layer:?}");
                    assert!(packed.attribute(PACKED_COLOR).is_some(), "{layer:?}");
                }
            }
        }
    }

    #[test]
    fn a_chunk_written_as_arrays_reads_back_the_same() {
        let (whole, _) = crate::terrain::stream::tests::gerach();
        let parts = Parts::new(whole);
        let options = Options {
            detailed: true,
            crops: true,
            trees: Trees::Simple,
            ground: true,
            foliage: true,
        };
        let (mut bytes, mut writing, mut reading, mut chunks) = (0, 0.0, 0.0, 0);
        let mut vertex_bytes = 0;
        let mut layers = std::collections::HashSet::new();
        let mut sample = Vec::new();
        for g in whole.groups().into_iter().step_by(40) {
            for index in whole.group_chunks(g) {
                let built = build_chunk(&parts, index, options, Default::default());
                let start = std::time::Instant::now();
                let mut out = Writer::default();
                write_built(&mut out, &built);
                writing += start.elapsed().as_secs_f64();
                let start = std::time::Instant::now();
                let mut r = Reader(&out.0);
                let back = read_built(&mut r).unwrap();
                r.done().unwrap();
                reading += start.elapsed().as_secs_f64();
                same(&built, &back, index);
                assert_eq!(built.missed, back.missed);
                for ((layer, a), (_, b)) in built.meshes.iter().zip(&back.meshes) {
                    // (Drawn as listed, no index buffer to upload, but the water's.)
                    assert_eq!(a.indices().is_some(), *layer == Layer::Water, "{layer:?}");
                    assert_eq!(a.primitive_topology(), b.primitive_topology());
                    assert_eq!(a.asset_usage, b.asset_usage);
                }
                layers.extend(built.meshes.iter().map(|(l, _)| *l));
                vertex_bytes += (built.meshes.iter())
                    .map(|(_, m)| m.get_vertex_size() as usize * m.count_vertices())
                    .sum::<usize>();
                bytes += out.0.len();
                chunks += 1;
                if sample.len() < 3 {
                    sample.push(out.0);
                }
            }
        }
        println!(
            "{chunks} chunks: {:.0} KB a chunk ({:.0} KB of vertices), written in {:.2} ms, \
             read in {:.2} ms",
            bytes as f64 / chunks as f64 / 1e3,
            vertex_bytes as f64 / chunks as f64 / 1e3,
            writing * 1e3 / chunks as f64,
            reading * 1e3 / chunks as f64
        );
        assert!(layers.len() >= 14, "{layers:?}");
        // Damaged: cut short, or a byte changed anywhere in the head of each mesh.
        for bytes in &sample {
            for n in (0..bytes.len()).step_by(997) {
                assert!(read_built(&mut Reader(&bytes[..n])).is_err());
            }
            for k in (0..bytes.len().min(4096)).step_by(7) {
                let mut bad = bytes.clone();
                bad[k] ^= 0x5a;
                let mut r = Reader(&bad);
                let _ = read_built(&mut r).and_then(|_| r.done());
            }
        }
    }
}
