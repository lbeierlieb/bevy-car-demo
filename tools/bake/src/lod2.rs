//! The survey's 3D buildings (LoD2, CityGML, 2 km tiles): boiled down once per tile into
//! a small cached product (`tools/bake/cache/lod2_<e>_<n>.bin`), which the bake reads
//! (`shapes.rs` matches them to the map's buildings).
//!
//! Per building (`bldg:Building`; Bavaria's tiles have no building parts): its id (a hash
//! of its `gml:id`), its ground surface (the footprint: outer ring and courtyards), its
//! wall and roof surfaces as planar polygons (outer ring and holes), every point in UTM
//! metres and metres above sea level (DHHN2016, as the DGM1), what it's for (`Purpose`),
//! whether it has an address of its own and whether it's young (`OLD_REGISTER`). A cached tile is kept
//! while `VERSION` is the same (bumped with any change to these rules or the file).

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use quick_xml::events::Event;

use crate::Error;
use crate::survey::Product;

/// Bumped with every change to the boil-down or its file: the cached tiles are boiled
/// again.
const VERSION: u32 = 3;

/// How the land register's ids of Bavaria's objects start that came from its old register
/// when it moved to ALKIS (the early 2010s), numbered in one go: what has another was put
/// in since, so it's a new building (or, rarely, an old one drawn anew).
const OLD_REGISTER: &str = "DEBYvAAAAAA";

/// A tile's side (m).
const TILE: f64 = 2000.0;

/// A point: east, north (UTM m), height (m above sea level).
pub type P3 = [f64; 3];

/// What a surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ground = 0,
    Wall = 1,
    Roof = 2,
}

/// A planar polygon: its outer ring, then its holes (not closed).
#[derive(Clone, Debug, Default)]
pub struct Surface {
    pub rings: Vec<Vec<P3>>,
}

/// What the survey says a building is for (`bldg:function`, the land register's codes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Purpose {
    /// Not told ("nach Quellenlage nicht zu spezifizieren") or none of these.
    #[default]
    Unknown = 0,
    Home = 1,
    /// "Wirtschaft oder Gewerbe": barns, workshops, halls, sheds, shops, inns alike.
    Business = 2,
    Garage = 3,
    /// A roof on posts: carports, wood stores.
    Canopy = 4,
    Church = 5,
    /// Schools, town halls, fire stations and the like.
    Public = 6,
    /// Transformer stations, waterworks' small buildings.
    Station = 7,
}

impl Purpose {
    /// A function code's ("31001_2000": the object's kind, the function).
    fn of_code(code: &str) -> Self {
        let (kind, function) = code.trim().split_once('_').unwrap_or((code, ""));
        match (kind, function.parse::<u32>().unwrap_or(0)) {
            ("31001", 1000..=1999) => Self::Home,
            ("31001", 2460..=2469) => Self::Garage,
            ("31001", 2500..=2599) => Self::Station,
            ("31001", 2000..=2999) => Self::Business,
            ("31001", 3040..=3049) => Self::Church,
            ("31001", 3000..=3999) => Self::Public,
            ("51009", 1610 | 1611) => Self::Canopy,
            _ => Self::Unknown,
        }
    }

    fn from_byte(byte: u8) -> Self {
        [
            Self::Unknown,
            Self::Home,
            Self::Business,
            Self::Garage,
            Self::Canopy,
            Self::Church,
            Self::Public,
            Self::Station,
        ]
        .get(usize::from(byte))
        .copied()
        .unwrap_or_default()
    }
}

/// One building of the survey.
#[derive(Clone, Debug, Default)]
pub struct Lod2 {
    pub id: u64,
    pub purpose: Purpose,
    /// Whether it has an address of its own.
    pub address: bool,
    /// Whether it came into the land register after `OLD_REGISTER`.
    pub young: bool,
    pub grounds: Vec<Surface>,
    pub walls: Vec<Surface>,
    pub roofs: Vec<Surface>,
}

impl Lod2 {
    /// The ground's height (m): the lowest point of its ground surfaces.
    pub fn ground(&self) -> f64 {
        (self.grounds.iter().flat_map(|s| &s.rings).flatten())
            .map(|p| p[2])
            .fold(f64::MAX, f64::min)
    }
}

/// An id from a `gml:id` (FNV-1a: the same everywhere).
fn id_of(name: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in name {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The buildings of a CityGML file.
pub fn parse(xml: &[u8]) -> Result<Vec<Lod2>, Error> {
    let err = |e: &dyn std::fmt::Display| -> Error { format!("LoD2: {e}").into() };
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut out = Vec::new();
    let mut building: Option<Lod2> = None;
    let mut kind: Option<Kind> = None;
    let mut polygon: Option<Surface> = None;
    let mut text: Option<String> = None;
    let mut function: Option<String> = None;
    let mut register: Option<String> = None;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf).map_err(|e| err(&e))? {
            Event::Start(e) => match e.local_name().as_ref() {
                "Building" => {
                    let mut id = 0;
                    for a in e.attributes() {
                        let a = a.map_err(|e| err(&e))?;
                        if a.key.as_ref() == "gml:id" {
                            id = id_of(a.value.as_bytes());
                        }
                    }
                    building = Some(Lod2 {
                        id,
                        ..Default::default()
                    });
                }
                "BuildingPart" => return Err("LoD2: building parts aren't read".into()),
                "function" if kind.is_none() => function = Some(String::new()),
                "externalObject" if building.is_some() => register = Some(String::new()),
                "address" => {
                    if let Some(b) = building.as_mut() {
                        b.address = true;
                    }
                }
                "GroundSurface" => kind = Some(Kind::Ground),
                "WallSurface" => kind = Some(Kind::Wall),
                "RoofSurface" => kind = Some(Kind::Roof),
                "Polygon" if kind.is_some() => polygon = Some(Surface::default()),
                "posList" if polygon.is_some() => text = Some(String::new()),
                _ => {}
            },
            Event::Text(t) => {
                if let Some(text) = (text.as_mut().or(function.as_mut())).or(register.as_mut()) {
                    let s: &str = t.as_ref();
                    text.push_str(s);
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                "function" => {
                    if let (Some(f), Some(b)) = (function.take(), building.as_mut()) {
                        b.purpose = Purpose::of_code(&f);
                    }
                }
                "externalObject" => {
                    if let (Some(id), Some(b)) = (register.take(), building.as_mut()) {
                        let id = id.trim();
                        b.young = id.starts_with("DEBY") && !id.starts_with(OLD_REGISTER);
                    }
                }
                "posList" => {
                    if let (Some(t), Some(p)) = (text.take(), polygon.as_mut()) {
                        let v: Vec<f64> = t
                            .split_ascii_whitespace()
                            .map(|s| s.parse::<f64>())
                            .collect::<Result<_, _>>()
                            .map_err(|e| err(&e))?;
                        let mut ring: Vec<P3> =
                            v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
                        if ring.len() > 1 && ring[0] == ring[ring.len() - 1] {
                            ring.pop();
                        }
                        p.rings.push(ring);
                    }
                }
                "Polygon" => {
                    if let (Some(p), Some(k), Some(b)) = (polygon.take(), kind, building.as_mut())
                        && p.rings.first().is_some_and(|r| r.len() >= 3)
                    {
                        match k {
                            Kind::Ground => b.grounds.push(p),
                            Kind::Wall => b.walls.push(p),
                            Kind::Roof => b.roofs.push(p),
                        }
                    }
                }
                "GroundSurface" | "WallSurface" | "RoofSurface" => kind = None,
                "Building" => {
                    if let Some(b) = building.take()
                        && !b.grounds.is_empty()
                        && !b.roofs.is_empty()
                    {
                        out.push(b);
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// A tile's buildings as cached: points as f32 off the tile's south-west corner (east,
/// north) and heights as f32, deflated.
fn encode(buildings: &[Lod2], tile: (i64, i64)) -> Vec<u8> {
    let (west, south) = (tile.0 as f64 * 1000.0, tile.1 as f64 * 1000.0);
    let mut out = Vec::new();
    out.extend(b"LOD2");
    out.extend(VERSION.to_le_bytes());
    out.extend((buildings.len() as u32).to_le_bytes());
    for b in buildings {
        out.extend(b.id.to_le_bytes());
        out.extend([b.purpose as u8, u8::from(b.address), u8::from(b.young)]);
        let surfaces: Vec<(Kind, &Surface)> = (b.grounds.iter().map(|s| (Kind::Ground, s)))
            .chain(b.walls.iter().map(|s| (Kind::Wall, s)))
            .chain(b.roofs.iter().map(|s| (Kind::Roof, s)))
            .collect();
        out.extend((surfaces.len() as u32).to_le_bytes());
        for (kind, s) in surfaces {
            out.push(kind as u8);
            out.extend((s.rings.len() as u32).to_le_bytes());
            for ring in &s.rings {
                out.extend((ring.len() as u32).to_le_bytes());
                for p in ring {
                    for v in [p[0] - west, p[1] - south, p[2]] {
                        out.extend((v as f32).to_le_bytes());
                    }
                }
            }
        }
    }
    miniz_oxide::deflate::compress_to_vec(&out, 6)
}

/// A cached tile's buildings, if of this version.
fn decode(file: &[u8], tile: (i64, i64)) -> Option<Vec<Lod2>> {
    let (west, south) = (tile.0 as f64 * 1000.0, tile.1 as f64 * 1000.0);
    let raw = miniz_oxide::inflate::decompress_to_vec(file).ok()?;
    let mut at = 0;
    let mut take = |n: usize| -> Option<&[u8]> {
        let bytes = raw.get(at..at + n)?;
        at += n;
        Some(bytes)
    };
    let u32_ = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let f32_ = |b: &[u8]| f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if take(4)? != b"LOD2" || u32_(take(4)?) != VERSION {
        return None;
    }
    let mut out = Vec::new();
    for _ in 0..u32_(take(4)?) {
        let mut b = Lod2 {
            id: u64::from_le_bytes(take(8)?.try_into().ok()?),
            purpose: Purpose::from_byte(take(1)?[0]),
            address: take(1)?[0] != 0,
            young: take(1)?[0] != 0,
            ..Default::default()
        };
        for _ in 0..u32_(take(4)?) {
            let kind = take(1)?[0];
            let mut s = Surface::default();
            for _ in 0..u32_(take(4)?) {
                let n = u32_(take(4)?) as usize;
                let bytes = take(12 * n)?;
                s.rings.push(
                    (bytes.chunks_exact(12))
                        .map(|c| [f32_(c) + west, f32_(&c[4..]) + south, f32_(&c[8..])])
                        .collect(),
                );
            }
            match kind {
                0 => b.grounds.push(s),
                1 => b.walls.push(s),
                _ => b.roofs.push(s),
            }
        }
        out.push(b);
    }
    Some(out)
}

/// One tile's buildings: from the cache, else boiled down from the CityGML.
fn one(tile: (i64, i64), boiled: &AtomicUsize) -> Result<Vec<Lod2>, Error> {
    let path = std::path::Path::new(crate::CACHE).join(format!("lod2_{}_{}.bin", tile.0, tile.1));
    if let Some(buildings) = std::fs::read(&path).ok().and_then(|f| decode(&f, tile)) {
        return Ok(buildings);
    }
    let buildings = parse(&Product::Lod2.tile(tile)?)
        .map_err(|e| format!("lod2 tile {}_{}: {e}", tile.0, tile.1))?;
    std::fs::create_dir_all(crate::CACHE)?;
    let file = encode(&buildings, tile);
    std::fs::write(&path, &file)?;
    boiled.fetch_add(1, Ordering::Relaxed);
    // (As the next bake will read them: rounded alike, or its trees' outlines differ.)
    Ok(decode(&file, tile).unwrap_or(buildings))
}

/// The buildings of these tiles (`(e, n)` in km, even), each once (a building is in one
/// tile, but the same id twice is kept once), on several threads.
pub fn buildings(tiles: &[(i64, i64)]) -> Result<Vec<Lod2>, Error> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let next = AtomicUsize::new(0);
    let boiled = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<Vec<Lod2>, String>>>> =
        Mutex::new(vec![None; tiles.len()]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&tile) = tiles.get(k) else { break };
                    let result = one(tile, &boiled).map_err(|e| e.to_string());
                    results.lock().unwrap()[k] = Some(result);
                }
            });
        }
    });
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for r in results.into_inner().unwrap() {
        for b in r.expect("every tile is done")? {
            if seen.insert(b.id) {
                out.push(b);
            }
        }
    }
    eprintln!(
        "LoD2: {} tiles ({} boiled down now), {} buildings",
        tiles.len(),
        boiled.load(Ordering::Relaxed),
        out.len()
    );
    Ok(out)
}

/// The tiles (`(e, n)` in km) of `TILE` covering these UTM boxes.
pub fn tiles(boxes: &[crate::survey::Area]) -> Vec<(i64, i64)> {
    let km = TILE as i64 / 1000;
    (crate::survey::covering(TILE as i64, boxes).into_keys())
        .map(|(e, n)| (e * km, n * km))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_citygml_building_is_read_and_cached() {
        let xml = br#"<?xml version="1.0"?><CityModel xmlns:gml="g" xmlns:bldg="b">
<cityObjectMember><bldg:Building gml:id="DEBY_LOD2_1">
<externalReference><externalObject><name>DEBYvAAAAACFZaJx</name></externalObject></externalReference>
<bldg:function>31001_2463</bldg:function><bldg:address><a/></bldg:address>
<bldg:boundedBy><bldg:GroundSurface gml:id="g1"><bldg:lod2MultiSurface><gml:MultiSurface>
<gml:surfaceMember><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>
626000 5548000 280 626010 5548000 280 626010 5548008 280 626000 5548008 280 626000 5548000 280
</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember>
</gml:MultiSurface></bldg:lod2MultiSurface></bldg:GroundSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:RoofSurface gml:id="r1"><bldg:lod2MultiSurface><gml:MultiSurface>
<gml:surfaceMember><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>
626000 5548000 286 626010 5548000 286 626010 5548004 289 626000 5548004 289 626000 5548000 286
</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember>
</gml:MultiSurface></bldg:lod2MultiSurface></bldg:RoofSurface></bldg:boundedBy>
</bldg:Building></cityObjectMember></CityModel>"#;
        let buildings = parse(xml).unwrap();
        assert_eq!(buildings.len(), 1);
        let b = &buildings[0];
        assert_eq!(b.grounds[0].rings[0].len(), 4);
        assert_eq!(b.roofs.len(), 1);
        assert_eq!(b.ground(), 280.0);
        let tile = (626, 5548);
        let back = decode(&encode(&buildings, tile), tile).unwrap();
        assert_eq!(back[0].id, b.id);
        for b in [b, &back[0]] {
            assert_eq!((b.purpose, b.address), (Purpose::Garage, true));
            assert!(b.young);
        }
        let (p, q) = (back[0].roofs[0].rings[0][2], b.roofs[0].rings[0][2]);
        assert!((0..3).all(|k| (p[k] - q[k]).abs() < 1e-3), "{p:?} {q:?}");
    }
}
