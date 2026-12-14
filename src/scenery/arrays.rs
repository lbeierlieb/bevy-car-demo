//! A chunk's built meshes as plain bytes and back (`write_built`, `read_built`): how the
//! web's Worker hands a chunk it built to the main thread (`worker`), one buffer it
//! transfers. Every mesh's attributes and indices as they are, to the bit (the native
//! tests round-trip Gerach's chunks), with a list of indices that only counts up
//! (`FlatMesh`'s and the others') sent as its length. Reading never panics: a damaged
//! buffer is an error.

// (Natively only the tests write chunks: the Worker's are the web's.)
#![cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

use super::{Built, Layer};

/// The attributes a chunk's meshes have, by their number in the bytes.
const ATTRIBUTES: [MeshVertexAttribute; 5] = [
    Mesh::ATTRIBUTE_POSITION,
    Mesh::ATTRIBUTE_NORMAL,
    Mesh::ATTRIBUTE_COLOR,
    Mesh::ATTRIBUTE_UV_0,
    Mesh::ATTRIBUTE_UV_1,
];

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
    Ok(Built {
        origin,
        meshes,
        outlines: Default::default(),
        missed,
    })
}

fn write_mesh(out: &mut Writer, mesh: &Mesh) {
    assert_eq!(mesh.primitive_topology(), PrimitiveTopology::TriangleList);
    let attributes: Vec<_> = mesh.attributes().collect();
    out.u8(attributes.len() as u8);
    for (attribute, values) in attributes {
        let k = (ATTRIBUTES.iter().position(|a| a.id == attribute.id))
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
            if indices.iter().enumerate().all(|(k, &i)| i as usize == k) {
                // Counting up: its length.
                out.u8(1);
                out.u32(indices.len() as u32);
            } else {
                out.u8(2);
                out.u32(indices.len() as u32);
                for i in indices {
                    out.u32(*i);
                }
            }
        }
        Some(Indices::U16(indices)) => {
            out.u8(3);
            out.u32(indices.len() as u32);
            for i in indices {
                out.0.extend_from_slice(&i.to_le_bytes());
            }
        }
    }
}

fn read_mesh(r: &mut Reader) -> Result<Mesh, String> {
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
            n => return Err(format!("{n} floats a vertex")),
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
            let n = r.u32()?;
            if n > vertices {
                return Err(format!("{n} indices of {vertices} vertices"));
            }
            Some(Indices::U32((0..n).collect()))
        }
        2 => {
            let n = r.count(4)?;
            let indices: Vec<u32> = (r.take(4 * n)?.as_chunks::<4>().0.iter())
                .map(|b| u32::from_le_bytes(*b))
                .collect();
            if indices.iter().any(|&i| i >= vertices) {
                return Err("an index past the vertices".into());
            }
            Some(Indices::U32(indices))
        }
        3 => {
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

    /// A chunk built and written as the Worker sends it reads back the same, mesh for
    /// mesh, to the bit (all the chunks of every 40th group of Gerach's whole map: every
    /// layer), and how big and how quick that is; a damaged buffer is an error, never a
    /// panic.
    #[test]
    fn a_chunk_written_as_arrays_reads_back_the_same() {
        let (whole, _) = crate::terrain::stream::tests::gerach();
        let parts = Parts::new(whole);
        let options = Options {
            detailed: true,
            crops: true,
        };
        let (mut bytes, mut writing, mut reading, mut chunks) = (0, 0.0, 0.0, 0);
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
                for ((_, a), (_, b)) in built.meshes.iter().zip(&back.meshes) {
                    assert_eq!(a.primitive_topology(), b.primitive_topology());
                    assert_eq!(a.asset_usage, b.asset_usage);
                }
                layers.extend(built.meshes.iter().map(|(l, _)| *l));
                bytes += out.0.len();
                chunks += 1;
                if sample.len() < 3 {
                    sample.push(out.0);
                }
            }
        }
        println!(
            "{chunks} chunks: {:.0} KB a chunk, written in {:.2} ms, read in {:.2} ms",
            bytes as f64 / chunks as f64 / 1e3,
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
