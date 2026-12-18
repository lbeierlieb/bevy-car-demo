//! The Bavarian surveying administration's (Bayerische Vermessungsverwaltung, open data
//! under CC BY 4.0) tiles in UTM zone 32, named by their south-west corner in UTM
//! kilometres (1 km; the LoD2's 2 km, at even kilometres): the lidar terrain model
//! (DGM1, the bake's heights), the 3D buildings (LoD2, CityGML), the aerial photos
//! (DOP40, 40 cm; their colour infrared, CIR40, from the DOP20's map service) and the
//! surface model (DOM20, 20 cm). Each is downloaded once into
//! `tools/bake/cache`; only the bake reads them (the world's detail boils each tile down
//! once into small cached products, so the bake stays within its memory), never the
//! game.
//!
//! `bake tiles` lists the tiles a map's chunks need and which are cached, `bake fetch`
//! downloads tiles.

use std::collections::BTreeMap;

use crate::chunks::Chunks;
use crate::{Error, Frame, Region};

/// A UTM box (east and north ranges, m) and what needs it (for the message when a tile
/// is missing).
pub type Area = ((f64, f64), (f64, f64), String);

/// What the survey offers, per tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    /// Ground heights, one-metre pixels, float32 GeoTIFF.
    Dgm1,
    /// Buildings with their real walls and roof faces (CityGML).
    Lod2,
    /// Aerial photos, 40 cm pixels, GeoTIFF.
    Dop40,
    /// The surface's heights (ground, trees, roofs), 20 cm pixels, GeoTIFF.
    Dom20,
    /// The aerial photos' colour infrared (near infrared, red, green), 40 cm pixels, from
    /// the DOP20's map service (the downloads have none), GeoTIFF with alpha.
    Cir40,
}

impl Product {
    pub const ALL: [Product; 5] = [
        Self::Dgm1,
        Self::Lod2,
        Self::Dop40,
        Self::Dom20,
        Self::Cir40,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dgm1 => "dgm1",
            Self::Lod2 => "lod2",
            Self::Dop40 => "dop40",
            Self::Dom20 => "dom20",
            Self::Cir40 => "cir40",
        }
    }

    pub fn parse(name: &str) -> Result<Self, Error> {
        (Self::ALL.into_iter())
            .find(|p| p.name() == name)
            .ok_or_else(|| {
                format!("no survey product {name}: dgm1, lod2, dop40, dom20 or cir40").into()
            })
    }

    /// Its tiles' side (m).
    pub fn size(self) -> i64 {
        match self {
            Self::Lod2 => 2000,
            _ => 1000,
        }
    }

    fn url(self, (e, n): (i64, i64)) -> String {
        let at = "https://download1.bayernwolke.de/a";
        match self {
            Self::Dgm1 => format!("{at}/dgm/dgm1/{e}_{n}.tif"),
            Self::Lod2 => format!("{at}/lod2/citygml/{e}_{n}.gml"),
            Self::Dop40 => format!("{at}/dop40/data/32{e}_{n}.tif"),
            Self::Dom20 => format!("{at}/dom20/DOM/32{e}_{n}_20_DOM.tif"),
            // A km at 40 cm, as the DOP40's pixels lie.
            Self::Cir40 => format!(
                "https://geoservices.bayern.de/od/wms/dop/v1/dop20?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS=by_dop20cir&STYLES=&CRS=EPSG:25832&BBOX={e}000,{n}000,{}000,{}000&WIDTH=2500&HEIGHT=2500&FORMAT=image/tiff",
                e + 1,
                n + 1
            ),
        }
    }

    /// The tile's name in the cache (the DGM1's as the bake always named it).
    fn file(self, (e, n): (i64, i64)) -> String {
        let extension = if self == Self::Lod2 { "gml" } else { "tif" };
        format!("bavaria_{}_{e}_{n}.{extension}", self.name())
    }

    /// Whether a download is the product's file, not an error page.
    fn looks_right(self, bytes: &[u8]) -> bool {
        match self {
            Self::Lod2 => {
                let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
                head.trim_start().starts_with("<?xml") && head.contains("CityModel")
            }
            _ => [b"II*\0", b"MM\0*", b"II+\0", b"MM\0+"]
                .iter()
                .any(|magic| bytes.starts_with(*magic)),
        }
    }

    /// Whether the cache has the tile (`(e, n)` in km).
    pub fn cached(self, tile: (i64, i64)) -> bool {
        std::path::Path::new(crate::CACHE)
            .join(self.file(tile))
            .exists()
    }

    /// The tile whose south-west corner is at `(e, n)` km: from the cache, else
    /// downloaded into it. A missing tile is an error naming the product, the tile and
    /// its address.
    pub fn tile(self, tile: (i64, i64)) -> Result<Vec<u8>, Error> {
        let url = self.url(tile);
        let fail = |e: Error| -> Error {
            format!("no {} tile {}_{} ({url}): {e}", self.name(), tile.0, tile.1).into()
        };
        let km = self.size() / 1000;
        if tile.0.rem_euclid(km) != 0 || tile.1.rem_euclid(km) != 0 {
            return Err(fail(
                format!("its tiles are {km} km, at multiples of that").into(),
            ));
        }
        crate::cached(&self.file(tile), || {
            let bytes = crate::get(&url)?;
            if !self.looks_right(&bytes) {
                return Err("the answer isn't the tile".into());
            }
            Ok(bytes)
        })
        .map_err(fail)
    }
}

/// The UTM boxes the bake reads: per chunk on the map or in the ring round them (`near`),
/// its square widened by `margin` (m).
pub fn reach(chunks: &Chunks, frame: &Frame, margin: f64) -> Vec<Area> {
    (0..chunks.chunks_x * chunks.chunks_z)
        .map(|c| chunks.grid_chunk(c))
        .filter(|&(x, z)| chunks.near((x, z)))
        .map(|(x, z)| {
            let (a, b) = chunks.square((x, z));
            (
                (frame.east + a.0 - margin, frame.east + b.0 + margin),
                (frame.north - b.1 - margin, frame.north - a.1 + margin),
                format!("chunk {x} {z} (or the ring round the map)"),
            )
        })
        .collect()
}

/// The tiles of `size` m covering the boxes (indices: UTM metres / size), each with what
/// first needs it.
pub fn covering(size: i64, boxes: &[Area]) -> BTreeMap<(i64, i64), &str> {
    let index = |v: f64| (v / size as f64).floor() as i64;
    let mut wanted = BTreeMap::new();
    for (east, north, what) in boxes {
        for e in index(east.0)..=index(east.1) {
            for n in index(north.0)..=index(north.1) {
                wanted.entry((e, n)).or_insert(what.as_str());
            }
        }
    }
    wanted
}

/// A product's tiles the bake of a map's chunks reads (the lidar's reach: the chunks, the
/// ring round them and the filters' margin), in km, with what needs each.
fn map_tiles(
    product: Product,
    lat: &str,
    lon: &str,
    list: &str,
) -> Result<BTreeMap<(i64, i64), String>, Error> {
    let (center, chunks) = crate::extent(lat, lon, list)?;
    let region = Region::at(center)?;
    if !matches!(region, Region::Bavaria) {
        return Err(format!("the survey's tiles are Bavaria's; this map is in {region:?}").into());
    }
    let frame = Frame::in_zone(center.0, center.1, region.zone());
    let boxes = reach(&chunks, &frame, crate::LIDAR_MARGIN);
    let size = product.size();
    let tiles = covering(size, &boxes);
    Ok((tiles.into_iter())
        .map(|((e, n), what)| ((e * size / 1000, n * size / 1000), what.to_owned()))
        .collect())
}

/// `bake tiles`: how many tiles a map needs per product, and which aren't cached yet.
pub fn list(lat: &str, lon: &str, list: &str) -> Result<(), Error> {
    for product in Product::ALL {
        let tiles = map_tiles(product, lat, lon, list)?;
        let (mut lo, mut hi) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
        for &(e, n) in tiles.keys() {
            lo = (lo.0.min(e), lo.1.min(n));
            hi = (hi.0.max(e), hi.1.max(n));
        }
        println!(
            "{}: {} tiles of {} km, east {}..{} km, north {}..{} km",
            product.name(),
            tiles.len(),
            product.size() / 1000,
            lo.0,
            hi.0,
            lo.1,
            hi.1
        );
        let missing: Vec<String> = (tiles.keys())
            .filter(|t| !product.cached(**t))
            .map(|(e, n)| format!("{e}_{n}"))
            .collect();
        print!(
            "  {} cached, {} missing",
            tiles.len() - missing.len(),
            missing.len()
        );
        if !missing.is_empty() {
            let shown = missing
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            let more = if missing.len() > 8 { " …" } else { "" };
            print!(" ({shown}{more})");
        }
        println!();
    }
    Ok(())
}

/// `bake fetch`: downloads a product's tiles into the cache: those named (`<e>_<n>` in
/// km), or every tile the map needs.
pub fn fetch(
    product: &str,
    lat: &str,
    lon: &str,
    list: &str,
    named: &[String],
) -> Result<(), Error> {
    let product = Product::parse(product)?;
    let all = map_tiles(product, lat, lon, list)?;
    let tiles: Vec<((i64, i64), String)> = if named.is_empty() {
        all.into_iter().collect()
    } else {
        let mut tiles = Vec::new();
        for name in named {
            let tile = name
                .split_once('_')
                .and_then(|(e, n)| Some((e.parse().ok()?, n.parse().ok()?)))
                .ok_or_else(|| format!("{name}: a tile is <east km>_<north km>"))?;
            let what = (all.get(&tile).cloned())
                .unwrap_or_else(|| "nothing on the map (named by hand)".into());
            tiles.push((tile, what));
        }
        tiles
    };
    for (k, (tile, what)) in tiles.iter().enumerate() {
        eprintln!(
            "{} of {}: {}_{} ({what})",
            k + 1,
            tiles.len(),
            tile.0,
            tile.1
        );
        let bytes = product.tile(*tile)?;
        eprintln!("  {} KiB", bytes.len() / 1024);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_the_chunks_and_their_ring() {
        // Three chunks in a row, the first's corner 2 m east of a tile's edge: the margin
        // reaches into the tile west of it.
        let chunks = Chunks::from_rects((0, 0), &[[0, 0, 2, 0]]).unwrap();
        let frame = Frame {
            center: (50.0, 10.8),
            zone: 32,
            east: 626_002.0,
            north: 5_548_500.0,
        };
        let boxes = reach(&chunks, &frame, 3.0);
        assert_eq!(boxes.len(), 3);
        let tiles = covering(1000, &boxes);
        assert_eq!(
            tiles.into_iter().collect::<Vec<_>>(),
            [
                ((625, 5548), "chunk 0 0 (or the ring round the map)"),
                ((626, 5548), "chunk 0 0 (or the ring round the map)")
            ]
        );
        // A chunk beside the map is read too.
        let ring = Chunks::from_rects((0, 0), &[[0, 0, 0, 0], [2, 0, 2, 0]]).unwrap();
        assert!(!ring.on((1, 0)) && ring.near((1, 0)) && !ring.near((4, 0)));
        assert_eq!(reach(&ring, &frame, 3.0).len(), 3);
        assert_eq!(
            Product::Dop40.file((626, 5548)),
            "bavaria_dop40_626_5548.tif"
        );
        assert_eq!(
            Product::Dom20.url((626, 5548)),
            "https://download1.bayernwolke.de/a/dom20/DOM/32626_5548_20_DOM.tif"
        );
        assert_eq!(
            covering(Product::Lod2.size(), &boxes)
                .into_keys()
                .collect::<Vec<_>>(),
            [(312, 2774), (313, 2774)]
        );
        assert!(Product::Lod2.tile((627, 5548)).is_err());
        assert!(Product::Dop40.looks_right(b"II*\0rest"));
        assert!(!Product::Lod2.looks_right(b"<html>Not found</html>"));
    }
}
